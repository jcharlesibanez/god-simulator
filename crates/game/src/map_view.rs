//! The map: drawing, pan/zoom, picking, brushing and labels.
//!
//! The world texture uses `Repeat` wrapping, so the east-west wrap is just a
//! UV rectangle that runs past [0, 1] horizontally.

use crate::herds;
use crate::fonts;
use crate::state::{Game, Tool};
// Rust: egui is an "immediate mode" GUI: the whole UI is described again in code every frame, rather than built once as objects.
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use worldgen::labels::LabelPath;
use worldgen::render::{self, MapMode};
use worldgen::rivers::RiverPath;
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
    // While choosing homelands for your people, clicks pick places and left drag pans.
    let placing = crate::designer::placing(&game.designer);
    let pan_drag = resp.dragged_by(egui::PointerButton::Secondary)
        || resp.dragged_by(egui::PointerButton::Middle)
        || ((game.tool == Tool::Select || placing) && resp.dragged_by(egui::PointerButton::Primary));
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

    if placing {
        // Rust: a "let chain": `if let PATTERN = x && cond && let ...` runs the block only when every pattern matches and every condition holds (one `if` instead of nested ones).
        if resp.clicked()
            && let Some((x, y, _)) = resp.interact_pointer_pos().and_then(cell_at) {
                // Rust: `game.life.as_ref()` and `&mut game.designer` borrow two different fields, which the compiler allows alongside the `world` borrow.
                if let Some(msg) = crate::designer::toggle_home(game.life.as_ref(), &mut game.designer, x as usize, y as usize) {
                    game.toast = Some((msg.to_string(), now));
                }
            }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    } else {
    // Rust: matching on an enum field. Tool::Raise | Tool::Lower shares one arm.
    match game.tool {
        Tool::Select => {
            // Click selects a herd's species if one is under the cursor, otherwise the feature there.
            if resp.clicked() {
                let pos = resp.interact_pointer_pos();
                // Towns first (they're small targets), then herds, then polities (political map), then features.
                let town = pos.and_then(|p| herds::hit(&game.settlement_hits, p));
                let polity = pos.and_then(cell_at).and_then(|(_, _, i)| {
                    let t = game.layers.territory.as_ref()?;
                    let o = *t.owner.get(i)?;
                    (game.mode == MapMode::Political && o != civ::NONE).then_some(o)
                });
                if let Some(sid) = town {
                    game.civ_sel = Some(crate::state::CivSel::Settlement(sid));
                    game.selection = None;
                    game.species_sel = None;
                    game.civ_rename = game.civ.as_ref().map(|c| c.settlements[sid as usize].name.clone()).unwrap_or_default();
                // Rust: `pos.and_then(|p| ...)` runs the hit test only if there is a click position.
                } else if let Some(id) = pos.and_then(|p| herds::hit(&game.herd_hits, p)) {
                    // Set the fields directly: calling game.select_species() would borrow all of `game`
                    // while `world` (borrowed from game.world) is still in use.
                    game.species_sel = Some(id);
                    game.selection = None;
                    game.civ_sel = None;
                    game.confirm_exterminate = None;
                    if let Some(life) = &game.life {
                        game.species_rename = life.species[id as usize].name.clone();
                    }
                } else if let Some(pid) = polity {
                    game.civ_sel = Some(crate::state::CivSel::Polity(pid));
                    game.selection = None;
                    game.species_sel = None;
                    game.civ_rename = game.civ.as_ref().map(|c| c.polities[pid as usize].name.clone()).unwrap_or_default();
                // Rust: a closure can be passed by name (cell_at) where a function is expected.
                } else if let Some((_, _, i)) = pos.and_then(cell_at) {
                    let id = world.feature_of[i];
                    game.selection = Some(id);
                    game.species_sel = None;
                    game.civ_sel = None;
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
        Tool::Smite => {
            // Strike while the left button is held: ~95% of animals at the centre per second.
            let held = resp.is_pointer_button_down_on()
                && ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            if held {
                // Rust: `if let (Some(..), Some(..))` needs both a cell under the cursor and a biosphere.
                if let (Some((x, y, _)), Some(life)) = (pointer.and_then(cell_at), game.life.as_mut()) {
                    let only = if game.smite_selected_only { game.species_sel } else { None };
                    let strength = 1.0 - (-3.0 * dt.min(0.1)).exp();
                    life.smite(&world.grid, x, y, game.brush_radius, strength, only);
                    // The people's numbers live in the civilisation; until they settle, the brush strikes them too.
                    if let Some(c) = game.civ.as_mut()
                        && only.is_none_or(|id| id == c.people) {
                            let hits = life.brush_hits(&world.grid, x, y, game.brush_radius);
                            c.smite(&hits, strength);
                        }
                }
            }
        }
    }
    }

    // --- Draw ---
    // Screen pixels covered by one map texel (the map has `s` texels per cell), to pick a level of detail.
    let s = worldgen::render::detail_scale(&world.grid) as f32;
    let texel_px = zoom / s;
    let tex = game.layers.texture(&ctx, world, game.mode, texel_px);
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
    let xf = herds::ViewXf { cx, cy, zoom, rect };
    // Polities tint the political map (the texture is rebuilt in the background when borders change).
    if let Some(c) = game.civ.as_ref()
        && let Some(ptex) = game.layers.polities(&ctx, world, c, now, texel_px)
        && game.mode == MapMode::Political {
            painter.image(ptex, rect, uv, Color32::WHITE);
        }
    // Atlas-style latitude/longitude grid on the political map.
    if game.mode == MapMode::Political {
        draw_graticule(&painter, world, xf);
    }
    // Rivers as vector lines, crisp at any zoom.
    game.layers.vectors(world);
    draw_rivers(&painter, world, &game.layers.rivers, game.mode, xf);
    // Life overlay (vegetation, biodiversity, a species' range) on top of the base map.
    if let Some(otex) =
        game.layers.life_overlay(&ctx, world, game.life.as_ref(), game.overlay, game.species_sel, now, texel_px)
    {
        painter.image(otex, rect, uv, Color32::WHITE);
    }
    // Or a civilisation overlay (technology, cultures, population, who knows a technique).
    if let (Some(kind), Some(c)) = (game.civ_overlay, game.civ.as_ref())
        && let Some(otex) = game.layers.civ_overlay(&ctx, world, c, kind, now, texel_px) {
            painter.image(otex, rect, uv, Color32::WHITE);
        }
    // Selection highlight drawn on top with the same mapping.
    if let Some(sel) = game.selection
        && let Some(stex) = game.layers.selection(&ctx, world, sel, texel_px) {
            painter.image(stex, rect, uv, Color32::WHITE);
        }

    // Names: seas and lands first, then polities (political map), then towns; none overlap.
    let mut placed: Vec<Rect> = Vec::new();
    draw_labels(&painter, world, &game.layers.labels, game.mode, game.selection, xf, &mut placed);
    if let Some(c) = game.civ.as_ref() {
        let sel_polity = match game.civ_sel {
            Some(crate::state::CivSel::Polity(p)) => Some(p),
            _ => None,
        };
        let sel_town = match game.civ_sel {
            Some(crate::state::CivSel::Settlement(t)) => Some(t),
            _ => None,
        };
        if game.mode == MapMode::Political
            && let Some(t) = &game.layers.territory {
                draw_polity_labels(&painter, world, c, t, sel_polity, xf, &mut placed);
            }
        draw_settlements(&painter, world, c, game.mode, sel_town, xf, &mut placed, &mut game.settlement_hits);
    } else {
        game.settlement_hits.clear();
    }

    // Herds and flocks, when zoomed in far enough.
    if let Some(life) = &game.life {
        herds::draw(&painter, world, life, xf, game.sim.anim, game.species_sel, game.people_art.as_ref(), &mut game.herd_hits);
        // Name the town under the cursor.
        if game.tool == Tool::Select && !placing
            && let (Some(p), Some(c)) = (pointer, game.civ.as_ref())
            && let Some(sid) = herds::hit(&game.settlement_hits, p) {
                let s = &c.settlements[sid as usize];
                tooltip(&painter, p, &format!("{} · {} of {}", s.name, s.kind().label().to_lowercase(), crate::ui::approx(s.pop as f64)));
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        // Name the species under the cursor (in Select mode).
        if game.tool == Tool::Select && !placing
            && let Some(id) = pointer.and_then(|p| herds::hit(&game.herd_hits, p)) {
                let p = pointer.unwrap() + Vec2::new(14.0, -6.0);
                let name = &life.species[id as usize].name;
                let font = FontId::proportional(14.0);
                let galley = painter.layout_no_wrap(name.clone(), font, Color32::WHITE);
                let bg = Rect::from_min_size(p - Vec2::new(4.0, 2.0), galley.size() + Vec2::new(8.0, 4.0));
                painter.rect_filled(bg, 3.0, Color32::from_black_alpha(190));
                painter.galley(p, galley, Color32::WHITE);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
    } else {
        game.herd_hits.clear();
    }
    draw_legend(&painter, game, rect);
    // Markers for the homelands being chosen.
    crate::designer::draw_homes(&painter, game, xf, w);

    // Brush cursor.
    if game.tool != Tool::Select && !placing
        && let Some(p) = pointer {
            // Rust: match on the tool to pick a colour; `_` covers Lower (Select never gets here).
            let color = match game.tool {
                Tool::Raise => Color32::from_rgb(255, 200, 80),
                Tool::Smite => Color32::from_rgb(255, 70, 50),
                _ => Color32::from_rgb(90, 170, 255),
            };
            painter.circle_stroke(p, game.brush_radius * zoom, Stroke::new(1.5, color));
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
}

// Colour scale for the life overlay, in the bottom-left corner of the map.
fn draw_legend(painter: &egui::Painter, game: &Game, rect: Rect) {
    // The civilisation overlay's legend if one is showing, else the life overlay's.
    let (legend, title) = match game.civ_overlay {
        Some(k) => (&game.layers.civ_legend, k.label()),
        None => (&game.layers.overlay_legend, game.overlay.label().to_string()),
    };
    // Rust: let-else with a reference pattern: `Some(l)` borrows the legend inside the Option.
    let Some(l) = legend else { return };
    if game.civ_overlay.is_none() && game.overlay == life::render::Overlay::Off {
        return;
    }
    let origin = rect.left_bottom() + Vec2::new(12.0, -54.0);
    let bg = Rect::from_min_size(origin, Vec2::new(210.0, 44.0));
    painter.rect_filled(bg, 4.0, Color32::from_black_alpha(170));
    let font = FontId::proportional(12.0);
    painter.text(origin + Vec2::new(8.0, 4.0), Align2::LEFT_TOP, title, font.clone(), Color32::WHITE);
    // Gradient bar drawn as thin slices between the two end colours.
    let bar = Rect::from_min_size(origin + Vec2::new(8.0, 20.0), Vec2::new(194.0, 8.0));
    let steps = 32;
    for k in 0..steps {
        let t = k as f32 / (steps - 1) as f32;
        // Rust: std::array::from_fn builds the [u8; 3] colour element by element.
        let c: [u8; 3] = std::array::from_fn(|i| (l.colors[0][i] as f32 * (1.0 - t) + l.colors[1][i] as f32 * t) as u8);
        let x0 = bar.left() + bar.width() * k as f32 / steps as f32;
        let slice = Rect::from_min_max(egui::pos2(x0, bar.top()), egui::pos2(x0 + bar.width() / steps as f32 + 0.5, bar.bottom()));
        painter.rect_filled(slice, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
    }
    let small = FontId::proportional(10.0);
    painter.text(bar.left_bottom() + Vec2::new(0.0, 2.0), Align2::LEFT_TOP, &l.low, small.clone(), Color32::LIGHT_GRAY);
    painter.text(bar.right_bottom() + Vec2::new(0.0, 2.0), Align2::RIGHT_TOP, &l.high, small, Color32::LIGHT_GRAY);
}

// Convert a screen point to world-cell coordinates for the current view.
fn screen_to_world(cx: f32, cy: f32, zoom: f32, rect: Rect, p: Pos2) -> Pos2 {
    egui::pos2(
        cx + (p.x - rect.center().x) / zoom,
        cy + (p.y - rect.center().y) / zoom,
    )
}

/// How a kind of feature is lettered.
struct LabelStyle {
    family: &'static str,
    /// Smallest and largest text height in screen points.
    min: f32,
    max: f32,
    /// Text height as a share of the feature's width across the label curve.
    fill: f32,
    /// Extra space between letters, as a share of the text height.
    tracking: f32,
    upper: bool,
}

// Cartographic convention: oceans and continents in spaced Roman capitals;
// seas and lakes in italic (water names lean); islands upright.
fn label_style(kind: FeatureKind) -> LabelStyle {
    match kind {
        FeatureKind::Ocean => LabelStyle { family: fonts::ROMAN, min: 12.0, max: 34.0, fill: 0.3, tracking: 0.55, upper: true },
        FeatureKind::Continent => LabelStyle { family: fonts::ROMAN, min: 12.0, max: 40.0, fill: 0.42, tracking: 0.4, upper: true },
        FeatureKind::Sea => LabelStyle { family: fonts::GARAMOND_ITALIC, min: 12.0, max: 26.0, fill: 0.45, tracking: 0.12, upper: false },
        FeatureKind::Island => LabelStyle { family: fonts::GARAMOND, min: 11.0, max: 24.0, fill: 0.5, tracking: 0.08, upper: false },
        FeatureKind::Lake => LabelStyle { family: fonts::GARAMOND_ITALIC, min: 11.0, max: 22.0, fill: 0.5, tracking: 0.06, upper: false },
    }
}

// One letter placed on screen: its galley (laid-out text), centre and rotation.
struct Glyph {
    galley: std::sync::Arc<egui::Galley>,
    centre: Pos2,
    angle: f32,
}

fn draw_labels(
    painter: &egui::Painter,
    world: &World,
    paths: &[Option<LabelPath>],
    mode: MapMode,
    selection: Option<u32>,
    xf: herds::ViewXf,
    placed: &mut Vec<Rect>,
) {
    let rect = xf.rect;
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
    // `placed` holds the letter boxes already drawn, for overlap checks.
    let period = w * xf.zoom;
    for f in order {
        let selected = selection == Some(f.id);
        let st = label_style(f.kind);
        let text = if st.upper { f.name.to_uppercase() } else { f.name.clone() };
        let (fg, halo) = label_colors(mode, f.kind.is_water(), selected);
        let font_at = |sz: f32| fonts::font(st.family, sz);
        // Letter widths in ems: measured at a fixed reference size, since text width scales linearly with size.
        let reference = 32.0;
        let widths: Vec<f32> = text
            .chars()
            .map(|ch| painter.layout_no_wrap(ch.to_string(), font_at(reference), fg).size().x / reference)
            .collect();
        let n = widths.len().max(1) as f32;
        let em_width: f32 = widths.iter().sum::<f32>() + st.tracking * (n - 1.0);
        // Candidate baselines: the curve through the feature (if it has one), and as a fallback a
        // straight line across the largest circle that fits inside the feature (so it can't cross the coast).
        let (ax, ay) = (f.anchor.0 as f32 + 0.5, f.anchor.1 as f32 + 0.5);
        let half = (f.anchor_room as f32).max(1.0);
        let straight = (vec![[ax - half, ay], [ax + half, ay]], f.anchor_room as f32 * 1.2 + 1.0);
        let mut candidates = vec![straight];
        // Rust: `paths.get(i)` is an Option<&Option<LabelPath>>; `.and_then(|p| p.as_ref())` flattens it to Option<&LabelPath>.
        if let Some(p) = paths.get(f.id as usize).and_then(|p| p.as_ref()) {
            candidates.push((p.points.clone(), p.thickness));
        }
        // Size from the feature's width, then shrunk so the name fits along the line (in screen points).
        let fit = |(pts, thickness): &(Vec<[f32; 2]>, f32)| {
            let line: Vec<Pos2> = pts.iter().map(|p| xf.to_screen(p[0], p[1])).collect();
            let len: f32 = line.windows(2).map(|s| s[0].distance(s[1])).sum();
            let size = (thickness * xf.zoom * st.fill).min(st.max).min(0.92 * len / em_width);
            (line, len, size)
        };
        let mut fits: Vec<(Vec<Pos2>, f32, f32)> = candidates.iter().map(fit).collect();
        // Use the curve (the last candidate) whenever the name fits on it legibly.
        let best = if fits.len() == 2 && (fits[1].2 >= st.min || fits[1].2 >= fits[0].2) { 1 } else { 0 };
        // Rust: swap_remove moves the chosen element out of the Vec (we don't need the rest).
        let (line, len, size) = fits.swap_remove(best);
        if size < st.min && !selected {
            continue;
        }
        let size = size.max(if selected { st.min } else { 0.0 });
        let total = em_width * size;
        // Lay letters out along the curve, centred.
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut at = (len - total) / 2.0;
        for (ch, cw) in text.chars().zip(&widths) {
            let gw = cw * size;
            let (p, angle) = point_on(&line, at + gw / 2.0);
            if !ch.is_whitespace() {
                let galley = painter.layout_no_wrap(ch.to_string(), font_at(size), fg);
                glyphs.push(Glyph { galley, centre: p, angle });
            }
            at += gw + st.tracking * size;
        }
        // Draw every wrapped copy that lands on screen.
        let base_x = line.first().map(|p| p.x).unwrap_or(0.0);
        let k0 = ((rect.left() - base_x - len) / period).floor() as i32 - 1;
        let k1 = ((rect.right() - base_x) / period).ceil() as i32 + 1;
        // Rust: `..=` makes the range include k1.
        for k in k0..=k1 {
            let shift = Vec2::new(k as f32 * period, 0.0);
            // Letter boxes for this copy, to test overlaps.
            let boxes: Vec<Rect> = glyphs.iter().map(|g| Rect::from_center_size(g.centre + shift, Vec2::splat(size * 0.8))).collect();
            // Rust: any() returns true as soon as the closure returns true for one item.
            if !boxes.iter().any(|b| rect.intersects(*b)) {
                continue;
            }
            // Skip if it would overlap an earlier label (the selected one always draws).
            if !selected && boxes.iter().any(|b| placed.iter().any(|p| p.intersects(*b))) {
                continue;
            }
            placed.extend(boxes);
            for g in &glyphs {
                draw_glyph(&painter, g, shift, fg, halo, size);
            }
        }
    }
}

// The point `dist` along a screen polyline, and the direction of travel there (radians).
fn point_on(line: &[Pos2], dist: f32) -> (Pos2, f32) {
    let mut d = dist;
    let segments = line.len().saturating_sub(1);
    // Rust: windows(2) yields each consecutive pair of points; enumerate adds the segment's index.
    for (i, s) in line.windows(2).enumerate() {
        let l = s[0].distance(s[1]);
        // Stop on the segment containing `dist` (or the last one, if `dist` runs past the end).
        if d <= l || i + 1 == segments {
            let t = if l > 0.0 { (d / l).clamp(0.0, 1.0) } else { 0.0 };
            let v = s[1] - s[0];
            return (s[0] + v * t, v.y.atan2(v.x));
        }
        d -= l;
    }
    (line[0], 0.0)
}

// One rotated letter with a halo: the letter drawn in the halo colour nudged
// in eight directions, then in its own colour on top.
fn draw_glyph(painter: &egui::Painter, g: &Glyph, shift: Vec2, fg: Color32, halo: Color32, size: f32) {
    // egui rotates text about its top-left corner, so offset that corner to put the letter's centre on the curve.
    let half = g.galley.size() / 2.0;
    let (sin, cos) = g.angle.sin_cos();
    let corner = g.centre + shift - Vec2::new(half.x * cos - half.y * sin, half.x * sin + half.y * cos);
    let r = (size / 14.0).clamp(1.0, 2.0);
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-0.7, -0.7), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7)] {
        // Rust: TextShape::new(...).with_angle(..) is a builder: each call returns the modified shape.
        let shape = egui::epaint::TextShape::new(corner + Vec2::new(dx * r, dy * r), g.galley.clone(), halo)
            .with_override_text_color(halo)
            .with_angle(g.angle);
        painter.add(shape);
    }
    painter.add(egui::epaint::TextShape::new(corner, g.galley.clone(), fg).with_angle(g.angle));
}

// (text colour, halo colour) for a label.
fn label_colors(mode: MapMode, water: bool, selected: bool) -> (Color32, Color32) {
    if selected {
        return (Color32::from_rgb(255, 236, 140), Color32::from_black_alpha(200));
    }
    match (mode, water) {
        (MapMode::Terrain, false) => (Color32::from_rgb(250, 244, 228), Color32::from_black_alpha(120)),
        (MapMode::Terrain, true) => (Color32::from_rgb(196, 220, 245), Color32::from_rgba_unmultiplied(5, 15, 40, 110)),
        (MapMode::Political, false) => (Color32::from_rgb(70, 54, 34), Color32::from_rgba_unmultiplied(237, 225, 195, 170)),
        (MapMode::Political, true) => (Color32::from_rgb(34, 74, 124), Color32::from_rgba_unmultiplied(168, 200, 224, 170)),
    }
}

// Faint lines every 15° of latitude and longitude, with the equator a little stronger.
fn draw_graticule(painter: &egui::Painter, world: &World, xf: herds::ViewXf) {
    let painter = painter.with_clip_rect(xf.rect);
    let (w, h) = (world.grid.width as f32, world.grid.height as f32);
    let faint = Stroke::new(1.0, Color32::from_rgba_unmultiplied(110, 90, 60, 45));
    let equator = Stroke::new(1.2, Color32::from_rgba_unmultiplied(110, 90, 60, 80));
    let top = xf.to_screen(0.0, 0.0).y.max(xf.rect.top());
    let bottom = xf.to_screen(0.0, h).y.min(xf.rect.bottom());
    // Meridians: one map-width period on screen, repeated across the view.
    let period = w * xf.zoom;
    for k in 0..24 {
        let x0 = xf.to_screen(w * k as f32 / 24.0, 0.0).x;
        // Rust: rem_euclid wraps the line's screen x into the window [left, left + period).
        let mut x = xf.rect.left() + (x0 - xf.rect.left()).rem_euclid(period);
        while x <= xf.rect.right() {
            painter.line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], faint);
            x += period;
        }
    }
    // Parallels from 75°N to 75°S.
    for k in -5..=5 {
        let lat = k as f32 * 15.0;
        let y = xf.to_screen(0.0, (90.0 - lat) / 180.0 * h).y;
        let stroke = if k == 0 { equator } else { faint };
        painter.line_segment([egui::pos2(xf.rect.left(), y), egui::pos2(xf.rect.right(), y)], stroke);
    }
}

// Rivers as lines that widen downstream. Small ones are skipped when zoomed out.
fn draw_rivers(painter: &egui::Painter, world: &World, rivers: &[RiverPath], mode: MapMode, xf: herds::ViewXf) {
    let painter = painter.with_clip_rect(xf.rect);
    let w = world.grid.width as f32;
    let thr = world.river_threshold;
    // Width grows with the log of flow, and gently with zoom.
    let zoom_k = (xf.zoom / 4.0).clamp(0.35, 3.0);
    let political = mode == MapMode::Political;
    let rgb = if political { render::POLITICAL_RIVER } else { render::TERRAIN_RIVER };
    let width = |flow: f32| {
        let base = 0.25 + 0.5 * (flow / thr).max(1.0).ln();
        // The political map shows rivers thinner, like an atlas.
        base * zoom_k * if political { 0.7 } else { 1.0 }
    };
    // Visible window in cell coordinates.
    let half_w = xf.rect.width() / 2.0 / xf.zoom;
    let half_h = xf.rect.height() / 2.0 / xf.zoom;
    let (vx0, vx1) = (xf.cx - half_w, xf.cx + half_w);
    let (vy0, vy1) = (xf.cy - half_h, xf.cy + half_h);
    for r in rivers {
        if width(r.max_flow) < 0.4 || r.bounds[3] < vy0 || r.bounds[1] > vy1 {
            continue;
        }
        // Which wrapped copies of this river overlap the view.
        let k0 = ((vx0 - r.bounds[2]) / w).ceil() as i32;
        let k1 = ((vx1 - r.bounds[0]) / w).floor() as i32;
        for k in k0..=k1 {
            let dx = k as f32 * w;
            // Draw as continuous polylines (joined smoothly), starting a new one only where the
            // width has changed noticeably, so the river widens downstream in steps too small to see.
            // Rust: a Vec of (screen point, width) pairs built with zip and map.
            let pts: Vec<(Pos2, f32)> =
                r.points.iter().zip(&r.flow).map(|(p, &f)| (xf.to_screen(p[0] + dx, p[1]), width(f))).collect();
            let mut run: Vec<Pos2> = Vec::new();
            let mut run_w = pts[0].1;
            for (i, &(p, wd)) in pts.iter().enumerate() {
                run.push(p);
                let last = i + 1 == pts.len();
                if last || (wd - run_w).abs() > 0.3 {
                    stroke_run(&painter, &run, run_w, rgb);
                    // The next run starts where this one ended, so there's no gap.
                    run.clear();
                    run.push(p);
                    run_w = wd;
                }
            }
        }
    }
}

// One stretch of river of (roughly) constant width. Hairlines fade instead of flickering.
fn stroke_run(painter: &egui::Painter, pts: &[Pos2], wd: f32, rgb: [u8; 3]) {
    if pts.len() < 2 || wd < 0.4 {
        return;
    }
    let alpha = (wd.min(1.0) * 230.0) as u8;
    let color = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], alpha);
    // Rust: Shape::line takes ownership of a Vec of points; to_vec() copies our slice into one.
    painter.add(egui::Shape::line(pts.to_vec(), Stroke::new(wd.max(1.0), color)));
}



// A small dark tooltip next to the cursor.
fn tooltip(painter: &egui::Painter, at: Pos2, text: &str) {
    let p = at + Vec2::new(14.0, -6.0);
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(14.0), Color32::WHITE);
    let bg = Rect::from_min_size(p - Vec2::new(4.0, 2.0), galley.size() + Vec2::new(8.0, 4.0));
    painter.rect_filled(bg, 3.0, Color32::from_black_alpha(190));
    painter.galley(p, galley, Color32::WHITE);
}

// Polity names in spaced Roman capitals, curving through their territory.
fn draw_polity_labels(
    painter: &egui::Painter,
    world: &World,
    c: &civ::Civ,
    t: &civ::territory::Territory,
    selected: Option<u32>,
    xf: herds::ViewXf,
    placed: &mut Vec<Rect>,
) {
    let painter = painter.with_clip_rect(xf.rect);
    let w = world.grid.width as f32;
    let period = w * xf.zoom;
    // Biggest first, the selected one before all.
    let mut order: Vec<&civ::Polity> = c.living_polities().filter(|p| t.labels.get(p.id as usize).is_some_and(|l| l.is_some())).collect();
    order.sort_by(|a, b| (selected != Some(a.id)).cmp(&(selected != Some(b.id))).then(b.regions.cmp(&a.regions)));
    for p in order {
        let Some(path) = t.labels[p.id as usize].as_ref() else { continue };
        let is_sel = selected == Some(p.id);
        let text = p.name.to_uppercase();
        let col = t.colors.get(p.id as usize).copied().unwrap_or(p.color);
        // Ink in a deep shade of the polity's own colour, on a parchment halo.
        let fg = if is_sel { Color32::from_rgb(120, 70, 0) } else { Color32::from_rgb(col[0] / 3, col[1] / 3, col[2] / 3) };
        let halo = Color32::from_rgba_unmultiplied(240, 230, 205, 150);
        let tracking = 0.45;
        let font_at = |sz: f32| fonts::font(fonts::ROMAN, sz);
        let reference = 32.0;
        let widths: Vec<f32> = text.chars().map(|ch| painter.layout_no_wrap(ch.to_string(), font_at(reference), fg).size().x / reference).collect();
        let n = widths.len().max(1) as f32;
        let em_width: f32 = widths.iter().sum::<f32>() + tracking * (n - 1.0);
        let line: Vec<Pos2> = path.points.iter().map(|q| xf.to_screen(q[0], q[1])).collect();
        let len: f32 = line.windows(2).map(|s| s[0].distance(s[1])).sum();
        let size = (path.thickness * xf.zoom * 0.33).min(28.0).min(0.95 * len / em_width);
        if size < 10.0 && !is_sel {
            continue;
        }
        let size = size.max(10.0);
        let total = em_width * size;
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut at = (len - total) / 2.0;
        for (ch, cw) in text.chars().zip(&widths) {
            let gw = cw * size;
            let (q, angle) = point_on(&line, at + gw / 2.0);
            if !ch.is_whitespace() {
                glyphs.push(Glyph { galley: painter.layout_no_wrap(ch.to_string(), font_at(size), fg), centre: q, angle });
            }
            at += gw + tracking * size;
        }
        let base_x = line.first().map(|q| q.x).unwrap_or(0.0);
        let k0 = ((xf.rect.left() - base_x - len) / period).floor() as i32 - 1;
        let k1 = ((xf.rect.right() - base_x) / period).ceil() as i32 + 1;
        for k in k0..=k1 {
            let shift = Vec2::new(k as f32 * period, 0.0);
            let boxes: Vec<Rect> = glyphs.iter().map(|g| Rect::from_center_size(g.centre + shift, Vec2::splat(size * 0.8))).collect();
            if !boxes.iter().any(|b| xf.rect.intersects(*b)) {
                continue;
            }
            if !is_sel && boxes.iter().any(|b| placed.iter().any(|q| q.intersects(*b))) {
                continue;
            }
            placed.extend(boxes);
            for g in &glyphs {
                draw_glyph(&painter, g, shift, fg, halo, size);
            }
        }
    }
}

/// Settlements as atlas symbols with their names: a dot for a village, a
/// ring for a town, a square for a city (with a ring for a great city), and
/// a star-in-circle for a capital. Smaller places appear as you zoom in.
#[allow(clippy::too_many_arguments)]
fn draw_settlements(
    painter: &egui::Painter,
    world: &World,
    c: &civ::Civ,
    mode: MapMode,
    selected: Option<u32>,
    xf: herds::ViewXf,
    placed: &mut Vec<Rect>,
    hits: &mut Vec<(Pos2, f32, u32)>,
) {
    use civ::Kind;
    hits.clear();
    let painter = painter.with_clip_rect(xf.rect);
    let g = world.grid;
    let w = g.width as f32;
    let region_px = c.land_cell() as f32 * xf.zoom;
    let political = mode == MapMode::Political;
    let (ink, paper) = if political {
        (Color32::from_rgb(58, 42, 28), Color32::from_rgb(240, 230, 205))
    } else {
        (Color32::from_rgb(250, 246, 236), Color32::from_rgb(20, 20, 24))
    };
    // Biggest first, so their names win the space.
    let mut towns: Vec<&civ::Settlement> = c.living_settlements().collect();
    towns.sort_by(|a, b| (selected != Some(a.id)).cmp(&(selected != Some(b.id))).then(b.pop.total_cmp(&a.pop)));
    for s in towns {
        let capital = c.is_capital(s.id);
        let kind = s.kind();
        // How zoomed in you must be to see this kind of place (capitals show a little sooner).
        let need = match kind {
            Kind::Metropolis | Kind::GreatCity => 0.0,
            Kind::City => 14.0,
            Kind::Town => 26.0,
            Kind::Village => 46.0,
        } * if capital { 0.6 } else { 1.0 };
        if region_px < need && selected != Some(s.id) {
            continue;
        }
        let (x, y) = g.xy(s.cell as usize);
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        // The copy of the map nearest the view centre.
        let x = x + ((xf.cx - x) / w).round() * w;
        let at = xf.to_screen(x, y);
        if !xf.rect.expand(60.0).contains(at) {
            continue;
        }
        let r = match kind {
            Kind::Village => 2.2,
            Kind::Town => 3.2,
            Kind::City => 3.8,
            Kind::GreatCity | Kind::Metropolis => 4.6,
        };
        let line = Stroke::new(1.2, paper);
        if capital {
            painter.circle_filled(at, r + 2.6, paper);
            painter.circle_stroke(at, r + 2.0, Stroke::new(1.3, ink));
            star(&painter, at, r + 0.6, ink);
        } else {
            match kind {
                Kind::Village => {
                    painter.circle_filled(at, r + 1.0, paper);
                    painter.circle_filled(at, r, ink);
                }
                Kind::Town => {
                    painter.circle_filled(at, r + 1.0, paper);
                    painter.circle_stroke(at, r - 0.4, Stroke::new(1.6, ink));
                }
                _ => {
                    let sq = Rect::from_center_size(at, Vec2::splat(r * 1.7));
                    painter.rect_filled(sq.expand(1.2), 1.0, paper);
                    painter.rect_filled(sq, 0.5, ink);
                    if kind >= Kind::GreatCity {
                        painter.circle_stroke(at, r + 2.8, Stroke::new(1.0, ink));
                        painter.circle_stroke(at, r + 3.8, line);
                    }
                }
            }
        }
        hits.push((at, r + 4.0, s.id));
        // The name, to the right of the symbol, unless it would overlap another.
        let (family, size) = match kind {
            _ if capital => (fonts::ROMAN, if kind >= Kind::City { 13.0 } else { 11.5 }),
            Kind::GreatCity | Kind::Metropolis => (fonts::ROMAN, 12.5),
            Kind::City => (fonts::GARAMOND, 14.0),
            Kind::Town => (fonts::GARAMOND, 12.5),
            Kind::Village => (fonts::GARAMOND_ITALIC, 11.5),
        };
        let text = if family == fonts::ROMAN { s.name.to_uppercase() } else { s.name.clone() };
        let fg = if selected == Some(s.id) { Color32::from_rgb(255, 214, 90) } else { ink };
        let galley = painter.layout_no_wrap(text, fonts::font(family, size), fg);
        let pos = at + Vec2::new(r + 4.5, -galley.size().y / 2.0);
        let bbox = Rect::from_min_size(pos, galley.size()).shrink(1.0);
        if selected != Some(s.id) && placed.iter().any(|q| q.intersects(bbox)) {
            continue;
        }
        placed.push(bbox);
        // A soft halo behind the letters for legibility on any ground.
        let halo = if political { Color32::from_rgba_unmultiplied(240, 230, 205, 170) } else { Color32::from_black_alpha(140) };
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            painter.galley_with_override_text_color(pos + Vec2::new(dx, dy), galley.clone(), halo);
        }
        painter.galley(pos, galley, fg);
    }
}

// A five-pointed star (for capitals).
fn star(painter: &egui::Painter, at: Pos2, r: f32, color: Color32) {
    // Rust: build the ten points of the star (outer and inner corners alternating) with an iterator over 0..10.
    let pts: Vec<Pos2> = (0..10)
        .map(|k| {
            let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
            let rr = if k % 2 == 0 { r } else { r * 0.45 };
            at + Vec2::new(a.cos() * rr, a.sin() * rr)
        })
        .collect();
    // A star isn't convex, so draw it as five triangles around the centre.
    for k in 0..5 {
        let tri = vec![at, pts[(2 * k + 9) % 10], pts[2 * k], pts[2 * k + 1]];
        painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
    }
}
