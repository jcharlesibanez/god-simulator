//! The map: drawing, pan/zoom, picking, brushing and labels.
//!
//! The world texture uses `Repeat` wrapping, so the east-west wrap is just a
//! UV rectangle that runs past [0, 1] horizontally.

use crate::state::{Game, Tool};
// Rust: egui is an "immediate mode" GUI: the whole UI is described again in code every frame, rather than built once as objects.
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use worldgen::render::MapMode;
use worldgen::{FeatureKind, World};

// Most screen points per cell when zoomed in.
const MAX_ZOOM: f32 = 40.0;

// Rust: plain &mut parameters — this function borrows the Game exclusively for its duration.
pub fn show(ui: &mut egui::Ui, game: &mut Game, dt: f32, now: f64) {
    // Claim all available space as one clickable, draggable canvas with a dark background.
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, Color32::from_rgb(12, 16, 24));

    // Nothing more to draw until a world exists.
    // Rust: let-else; from here `world` is &mut World, borrowed out of `game`.
    let Some(world) = game.world.as_mut() else {
        return;
    };
    let (w, h) = (world.grid.width as f32, world.grid.height as f32);
    // Rust: two simultaneous &mut borrows (game.world and game.view) are allowed because they are different fields. The borrow checker tracks fields separately.
    let view = &mut game.view;

    // --- Fit / clamp zoom so the map always fills the viewport vertically ---
    // Can't zoom out past the map's full height.
    let min_zoom = rect.height() / h;
    if view.needs_fit {
        view.zoom = min_zoom;
        view.cx = w / 2.0;
        view.cy = h / 2.0;
        view.needs_fit = false;
    }
    // Jump to a requested cell (e.g. from the atlas) and zoom in a bit.
    // Rust: take() reads the Option and resets it to None in one step, so the jump happens only once.
    if let Some((x, y)) = game.center_on.take() {
        view.cx = x as f32 + 0.5;
        view.cy = y as f32 + 0.5;
        view.zoom = view.zoom.max(min_zoom * 2.5);
    }

    // --- Input ---
    let ctx = ui.ctx().clone();
    let pointer = resp.hover_pos();
    if let Some(p) = pointer {
        // Scroll to zoom, keeping the point under the cursor fixed.
        // Rust: ui.input takes a closure that receives the input state; the closure's return value is passed back out.
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let before = screen_to_world(view.cx, view.cy, view.zoom, rect, p);
            view.zoom = (view.zoom * (scroll * 0.0025).exp()).clamp(min_zoom, MAX_ZOOM);
            view.cx = before.x - (p.x - rect.center().x) / view.zoom;
            view.cy = before.y - (p.y - rect.center().y) / view.zoom;
        }
    }
    // Right/middle drag always pans; left drag pans only in Select mode.
    let pan_drag = resp.dragged_by(egui::PointerButton::Secondary)
        || resp.dragged_by(egui::PointerButton::Middle)
        || (game.tool == Tool::Select && resp.dragged_by(egui::PointerButton::Primary));
    if pan_drag {
        let d = resp.drag_delta();
        view.cx -= d.x / view.zoom;
        view.cy -= d.y / view.zoom;
    }
    // Keyboard panning (unless typing in a text box); constant speed on screen at any zoom.
    if !ctx.egui_wants_keyboard_input() {
        let speed = 600.0 * dt / view.zoom;
        // Rust: this closure mutates `view` (captured &mut) while reading `i`.
        ui.input(|i| {
            if i.key_down(egui::Key::ArrowLeft) || i.key_down(egui::Key::A) {
                view.cx -= speed;
            }
            if i.key_down(egui::Key::ArrowRight) || i.key_down(egui::Key::D) {
                view.cx += speed;
            }
            if i.key_down(egui::Key::ArrowUp) || i.key_down(egui::Key::W) {
                view.cy -= speed;
            }
            if i.key_down(egui::Key::ArrowDown) || i.key_down(egui::Key::S) {
                view.cy += speed;
            }
        });
    }
    // Keep the zoom in range, wrap x, and stop y at the poles.
    view.zoom = view.zoom.clamp(min_zoom, MAX_ZOOM);
    view.cx = view.cx.rem_euclid(w);
    let half_h = rect.height() / 2.0 / view.zoom;
    view.cy = view.cy.clamp(half_h, (h - half_h).max(half_h));

    let (cx, cy, zoom) = (view.cx, view.cy, view.zoom);
    // Screen point → (x, y, cell index), or None off the top/bottom of the map.
    // Rust: a closure can declare its return type with `->`, like a function.
    let cell_at = |p: Pos2| -> Option<(f32, f32, usize)> {
        let wp = screen_to_world(cx, cy, zoom, rect, p);
        if wp.y < 0.0 || wp.y >= h {
            return None;
        }
        let x = wp.x.rem_euclid(w);
        let i = world.grid.idx(x as usize, wp.y as usize);
        Some((x, wp.y, i))
    };

    // Remember the hovered cell for the status bar.
    // Rust: c.2 accesses the third element of a tuple.
    game.hover = pointer.and_then(|p| cell_at(p).map(|c| c.2));

    // Rust: matching on an enum field. Tool::Raise | Tool::Lower shares one arm.
    match game.tool {
        Tool::Select => {
            // Click selects the feature under the cursor.
            if resp.clicked() {
                // Rust: a closure can be passed by name (cell_at) where a function is expected.
                if let Some((_, _, i)) = resp.interact_pointer_pos().and_then(cell_at) {
                    let id = world.feature_of[i];
                    game.selection = Some(id);
                    game.rename_buf = world.features[id as usize].name.clone();
                }
            }
        }
        Tool::Raise | Tool::Lower => {
            // Brush while the left button is held on the map.
            let painting = resp.is_pointer_button_down_on()
                && ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            if painting {
                if let Some((x, y, _)) = pointer.and_then(cell_at) {
                    // Rust: if-else as an expression again, producing an f32.
                    let sign = if game.tool == Tool::Raise { 1.0 } else { -1.0 };
                    let r = game.brush_radius;
                    // Strength is per second, scaled by frame time (capped so a stall can't make a huge jump).
                    world.apply_brush(x, y, r, sign * game.brush_strength * dt.min(0.1));
                    // Redraw the affected rows, with a margin for hillshade and coastlines.
                    let y0 = (y - r - 2.0).max(0.0) as usize;
                    let y1 = (y + r + 3.0) as usize;
                    game.layers.update_rows(world, game.mode, y0, y1);
                    game.brushing = true;
                }
            // Button released: stop brushing and ask for a recompute.
            } else if game.brushing {
                game.brushing = false;
                game.derived_dirty = true;
            }
        }
    }

    // --- Draw ---
    let tex = game.layers.texture(&ctx, world, game.mode);
    // Visible part of the map in texture coordinates; x can go past [0, 1] and Repeat wraps it.
    let uv = Rect::from_min_max(
        egui::pos2(
            (cx - rect.width() / 2.0 / zoom) / w,
            (cy - rect.height() / 2.0 / zoom) / h,
        ),
        egui::pos2(
            (cx + rect.width() / 2.0 / zoom) / w,
            (cy + rect.height() / 2.0 / zoom) / h,
        ),
    );
    // Rust: Color32::WHITE is an associated constant on the Color32 type.
    painter.image(tex, rect, uv, Color32::WHITE);
    // Selection highlight drawn on top with the same mapping.
    if let Some(sel) = game.selection {
        let stex = game.layers.selection(&ctx, world, sel);
        painter.image(stex, rect, uv, Color32::WHITE);
    }

    draw_labels(&painter, world, game.mode, game.selection, cx, cy, zoom, rect);

    // Brush cursor.
    if game.tool != Tool::Select {
        if let Some(p) = pointer {
            let color = if game.tool == Tool::Raise {
                Color32::from_rgb(255, 200, 80)
            } else {
                Color32::from_rgb(90, 170, 255)
            };
            painter.circle_stroke(p, game.brush_radius * zoom, Stroke::new(1.5, color));
        }
    }

    // Hint that a recompute is under way.
    if game.recompute_job.is_some() || game.derived_dirty {
        painter.text(
            rect.right_bottom() + Vec2::new(-12.0, -10.0),
            Align2::RIGHT_BOTTOM,
            "Updating climate & rivers…",
            FontId::proportional(14.0),
            Color32::from_rgb(255, 230, 150),
        );
    }
    // Rust: `now` isn't used yet; this silences the unused-parameter warning.
    let _ = now;
}

// Convert a screen point to world-cell coordinates for the current view.
fn screen_to_world(cx: f32, cy: f32, zoom: f32, rect: Rect, p: Pos2) -> Pos2 {
    egui::pos2(
        cx + (p.x - rect.center().x) / zoom,
        cy + (p.y - rect.center().y) / zoom,
    )
}

// Rust: #[allow(..)] silences a specific lint. Clippy is Rust's official linter (`cargo clippy`).
#[allow(clippy::too_many_arguments)]
fn draw_labels(
    painter: &egui::Painter,
    world: &World,
    mode: MapMode,
    selection: Option<u32>,
    cx: f32,
    cy: f32,
    zoom: f32,
    rect: Rect,
) {
    let w = world.grid.width as f32;
    // Rust: shadowing: the new `painter` (clipped to the map) hides the borrowed one passed in.
    let painter = painter.with_clip_rect(rect);
    // Draw the most important labels first and skip any that would overlap
    // one already placed.
    // Lower numbers draw first.
    // Rust: a closure whose body is a single match expression.
    let priority = |k: FeatureKind| match k {
        FeatureKind::Ocean => 0,
        FeatureKind::Continent => 1,
        FeatureKind::Sea => 2,
        FeatureKind::Island => 3,
        FeatureKind::Lake => 4,
    };
    // Rust: a Vec of references — it borrows the features rather than copying them, so `world` must stay alive while `order` exists.
    let mut order: Vec<&worldgen::Feature> = world.features.iter().collect();
    // Selected feature first, then by priority, then biggest first.
    // Rust: tuples sort element by element, which gives a multi-level sort. false < true, so the selected feature (false) comes first.
    order.sort_by_key(|f| (selection != Some(f.id), priority(f.kind), std::cmp::Reverse(f.cells)));
    // Rectangles of labels already drawn, for overlap checks.
    let mut placed: Vec<Rect> = Vec::new();
    for f in order {
        let selected = selection == Some(f.id);
        // Rust: this line ends with an end-of-line comment.
        let extent = (f.cells as f32).sqrt() * zoom; // rough on-screen size
        let room = f.anchor_room as f32 * zoom;
        // Hide labels for features too small on screen, or without room for text.
        let visible = selected
            || match f.kind {
                FeatureKind::Ocean => extent > 120.0,
                FeatureKind::Continent => extent > 80.0 && room > 10.0,
                FeatureKind::Sea | FeatureKind::Island => extent > 90.0 && room > 12.0,
                FeatureKind::Lake => extent > 110.0 && room > 14.0,
            };
        if !visible {
            continue;
        }
        // Font size grows with on-screen size, within limits per kind.
        let size = match f.kind {
            FeatureKind::Ocean => (extent * 0.045).clamp(12.0, 26.0),
            FeatureKind::Continent => (extent * 0.06).clamp(12.0, 30.0),
            _ => (extent * 0.07).clamp(10.0, 18.0),
        };
        // Oceans and continents get spaced capitals.
        let text = match f.kind {
            FeatureKind::Ocean | FeatureKind::Continent => spaced_caps(&f.name),
            _ => f.name.clone(),
        };
        // Rust: a function returning a tuple, destructured straight into two variables.
        let (fg, halo) = label_colors(mode, f.kind.is_water(), selected);
        let font = FontId::proportional(size);

        // Screen position of the label anchor; one map-width apart on screen is `period`.
        let base_x = rect.center().x + (f.anchor.0 as f32 + 0.5 - cx) * zoom;
        let sy = rect.center().y + (f.anchor.1 as f32 + 0.5 - cy) * zoom;
        let period = w * zoom;
        // Draw every wrapped copy that lands on screen.
        let k0 = ((rect.left() - base_x) / period).floor() as i32 - 1;
        let k1 = ((rect.right() - base_x) / period).ceil() as i32 + 1;
        // Rust: `..=` makes the range include k1.
        for k in k0..=k1 {
            let sx = base_x + k as f32 * period;
            // Skip copies well off screen.
            if sx < rect.left() - 400.0 || sx > rect.right() + 400.0 {
                continue;
            }
            let pos = egui::pos2(sx, sy);
            // Rust: layout_no_wrap takes ownership of its String, so we clone; `text` is still needed below.
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), fg);
            // Skip if it would overlap an earlier label (the selected one always draws).
            let r = Rect::from_center_size(pos, galley.size()).expand(3.0);
            // Rust: any() returns true as soon as the closure returns true for one item.
            if !selected && placed.iter().any(|p| p.intersects(r)) {
                continue;
            }
            placed.push(r);
            // Draw a halo by drawing the text offset in 8 directions in the outline colour, then the text on top.
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                // Rust: `pos + Vec2` works because egui implements the Add trait (operator overloading) for these types.
                painter.text(pos + Vec2::new(dx, dy), Align2::CENTER_CENTER, &text, font.clone(), halo);
            }
            painter.text(pos, Align2::CENTER_CENTER, &text, font.clone(), fg);
        }
    }
}

// (text colour, halo colour) for a label.
fn label_colors(mode: MapMode, water: bool, selected: bool) -> (Color32, Color32) {
    if selected {
        return (Color32::from_rgb(255, 236, 140), Color32::from_black_alpha(220));
    }
    match (mode, water) {
        (MapMode::Terrain, false) => (Color32::from_rgb(250, 246, 236), Color32::from_black_alpha(200)),
        (MapMode::Terrain, true) => (Color32::from_rgb(190, 216, 245), Color32::from_rgba_unmultiplied(5, 15, 40, 200)),
        (MapMode::Political, false) => (Color32::from_rgb(78, 62, 40), Color32::from_rgba_unmultiplied(237, 225, 195, 220)),
        (MapMode::Political, true) => (Color32::from_rgb(38, 80, 130), Color32::from_rgba_unmultiplied(168, 200, 224, 220)),
    }
}

/// "Vonpas Ocean" → "V O N P A S   O C E A N" (classic cartographic style).
// Rust: iterator chain: split into words, upper-case each and join its letters with spaces, then join the words with three spaces.
fn spaced_caps(s: &str) -> String {
    // Space out each word's letters; three spaces between words.
    s.split_whitespace()
        .map(|word| word.to_uppercase().chars().map(String::from).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("   ")
}
