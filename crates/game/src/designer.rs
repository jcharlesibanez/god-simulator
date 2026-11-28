//! Your People: the window where the player draws their intelligent species,
//! has the local AI paint it as a field-guide plate, sets its nature, and
//! picks one or more homelands on the map.
//!
//! Steps:
//! 1. **Draw & paint**: sketch on the paper, describe the creature in a few
//!    words, and ask the painter for four portraits (or use the sketch as is).
//!    Pick the one you like; redraw or repaint as often as you like.
//! 2. **Nature**: name them and set their body, diet, climate and habits.
//! 3. **Homelands**: click the map to choose where they first live (any
//!    number of places, on any continents), then bring them forth.

use crate::jobs::Job;
use crate::painter::{self, Status};
use crate::sketch::{self, Cutout, SKETCH_PX, Stroke};
use crate::state::Game;
use bevy_egui::egui::{self, Color32, ColorImage, Pos2, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use life::people;
use life::{People, Traits};

/// Which page of the designer is showing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Draw,
    Nature,
    Homelands,
}

/// One candidate portrait.
pub struct Variant {
    /// The portrait as PNG (what gets saved).
    pub png: Vec<u8>,
    pub tex: TextureHandle,
    /// The creature cut out of it, for the map icon (None if nothing could be found).
    pub cut: Option<Cutout>,
    pub icon_tex: Option<TextureHandle>,
    /// Painted by the AI (false: the sketch itself).
    pub painted: bool,
}

/// Everything the designer remembers between frames.
pub struct Designer {
    pub open: bool,
    pub step: Step,
    /// Finished strokes, oldest first, and strokes undone (for redo).
    pub strokes: Vec<Stroke>,
    redo: Vec<Stroke>,
    /// The stroke being drawn right now.
    current: Option<Stroke>,
    /// Pen width (fraction of the canvas side) and whether it rubs out.
    pub pen: f32,
    pub eraser: bool,
    pub description: String,
    /// How closely the painter follows the lines.
    pub follow: f32,
    /// Seed for the next painting; moves on each time so "Paint again" gives new ones.
    pub seed: u32,
    pub variants: Vec<Variant>,
    pub chosen: Option<usize>,
    /// Portraits being painted.
    pub job: Option<Job<Result<Vec<Vec<u8>>, String>>>,
    /// The sketch (PNG) the current portraits were painted from.
    sketch_png: Vec<u8>,
    pub error: Option<String>,
    pub name: String,
    pub traits: Traits,
    /// Traits have been initialised (they're suggested once, then the player's).
    traits_ready: bool,
    /// Chosen homelands, as life regions.
    pub homes: Vec<usize>,
}

impl Default for Designer {
    fn default() -> Self {
        Designer {
            open: false,
            step: Step::Draw,
            strokes: Vec::new(),
            redo: Vec::new(),
            current: None,
            pen: 0.012,
            eraser: false,
            description: String::new(),
            follow: 0.75,
            seed: (crate::state::random_seed() % 1_000_000) as u32,
            variants: Vec::new(),
            chosen: None,
            job: None,
            sketch_png: Vec::new(),
            error: None,
            name: String::new(),
            // Placeholder until the Nature step suggests real ones.
            traits: people::suggested_traits(&life::Env::default(), &[]),
            traits_ready: false,
            homes: Vec::new(),
        }
    }
}

/// Portrait and icon textures of the living people, for the map and panels.
pub struct PeopleArt {
    /// Which species they belong to.
    pub id: u32,
    pub portrait: TextureHandle,
    pub icon: TextureHandle,
    /// Icon width ÷ height.
    pub icon_aspect: f32,
}

// Uploads an RGBA image as a smoothly filtered texture.
fn texture(ctx: &egui::Context, name: &str, rgba: &[u8], w: usize, h: usize) -> TextureHandle {
    ctx.load_texture(name, ColorImage::from_rgba_unmultiplied([w, h], rgba), TextureOptions::LINEAR)
}

/// Keeps `game.people_art` in step with the living people (decoding their
/// saved images once). Call every frame before drawing.
pub fn sync_art(ctx: &egui::Context, game: &mut Game) {
    // Rust: chained Option methods: the people's id and record, if there is a living people.
    let current = game.life.as_ref().and_then(|b| b.people()).map(|s| s.id);
    if game.people_art.as_ref().map(|a| a.id) == current {
        return;
    }
    game.people_art = None;
    // Rust: let-else chain: give up quietly (no art) if anything is missing or won't decode.
    let Some(id) = current else { return };
    let Some(rec) = game.life.as_ref().and_then(|b| b.species[id as usize].people.as_deref()) else { return };
    let (Ok((pw, ph, prgba)), Ok((iw, ih, irgba))) = (sketch::decode_png(&rec.portrait_png), sketch::decode_png(&rec.icon_png)) else {
        return;
    };
    game.people_art = Some(PeopleArt {
        id,
        portrait: texture(ctx, "people-portrait", &prgba, pw, ph),
        icon: texture(ctx, "people-icon", &irgba, iw, ih),
        icon_aspect: iw as f32 / ih.max(1) as f32,
    });
}

/// Opens the designer (or, if the people already live, selects them).
pub fn open(game: &mut Game) {
    if let Some(id) = game.life.as_ref().and_then(|b| b.people()).map(|s| s.id) {
        game.select_species(Some(id));
        return;
    }
    game.designer.open = true;
    // Free the GPU from the scribe's model, then wake the painter so its models load while the player draws.
    game.scribe.unload();
    game.painter.ensure_started();
}

/// Collects finished portraits. Call every frame.
pub fn poll(ctx: &egui::Context, game: &mut Game) {
    let d = &mut game.designer;
    let Some(result) = d.job.as_ref().and_then(Job::poll) else { return };
    d.job = None;
    match result {
        Ok(pngs) => {
            // Rust: into_iter() consumes the Vec, handing each PNG over by value; filter_map drops any that fail to decode.
            let new: Vec<Variant> = pngs.into_iter().enumerate().filter_map(|(k, png)| make_variant(ctx, &format!("variant-{k}"), png, true)).collect();
            if new.is_empty() {
                d.error = Some("The painter sent back nothing usable".into());
            }
            d.variants = new;
            d.chosen = None;
        }
        Err(e) => d.error = Some(format!("Painting failed: {e}")),
    }
}

// Decodes a portrait, cuts out its creature, and makes textures for both.
fn make_variant(ctx: &egui::Context, name: &str, png: Vec<u8>, painted: bool) -> Option<Variant> {
    // Rust: `.ok()?` turns the Result into an Option and returns None from this function on error.
    let (w, h, rgba) = sketch::decode_png(&png).ok()?;
    let cut = sketch::cut_out(&rgba, w, h);
    let icon_tex = cut.as_ref().map(|c| texture(ctx, &format!("{name}-icon"), &c.rgba, c.w, c.h));
    Some(Variant { tex: texture(ctx, name, &rgba, w, h), png, cut, icon_tex, painted })
}

/// The designer window (or, while choosing homelands, its small panel).
pub fn window(ctx: &egui::Context, game: &mut Game, now: f64) {
    if !game.designer.open {
        return;
    }
    if game.designer.step == Step::Homelands {
        homelands_panel(ctx, game, now);
        return;
    }
    let mut open = true;
    egui::Window::new(RichText::new("Your People").font(crate::fonts::font(crate::fonts::ROMAN, 18.0)))
        .id(egui::Id::new("designer"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().center() - Vec2::new(470.0, 300.0))
        .show(ctx, |ui| {
            // Rust: match on a Copy enum value read out of the struct.
            match game.designer.step {
                Step::Draw => draw_step(ui, game),
                Step::Nature => nature_step(ui, game),
                Step::Homelands => {}
            }
        });
    if !open {
        game.designer.open = false;
    }
}

// Page 1: the canvas on the left, words and portraits on the right.
fn draw_step(ui: &mut egui::Ui, game: &mut Game) {
    // Rust: destructuring a &mut Game into separate &mut borrows of the fields this page needs.
    let Game { designer: d, painter, .. } = game;
    let status = painter.status();
    let mut paint = false;
    let mut use_sketch = false;
    let mut retry = false;
    ui.horizontal_top(|ui| {
        // --- Left: drawing tools and canvas ---
        ui.vertical(|ui| {
            ui.label(RichText::new("Draw your species").strong());
            ui.horizontal(|ui| {
                // Rust: an array of (label, width) pairs; selectable_value writes the width into d.pen when clicked.
                for (label, w) in [("Fine", 0.006), ("Pen", 0.012), ("Bold", 0.024)] {
                    if ui.selectable_label(!d.eraser && (d.pen - w).abs() < 1e-4, label).clicked() {
                        d.pen = w;
                        d.eraser = false;
                    }
                }
                ui.toggle_value(&mut d.eraser, "Eraser");
                ui.separator();
                if ui.add_enabled(!d.strokes.is_empty(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                    undo(d);
                }
                if ui.add_enabled(!d.redo.is_empty(), egui::Button::new("Redo")).clicked() {
                    redo(d);
                }
                if ui.add_enabled(!d.strokes.is_empty(), egui::Button::new("Clear")).clicked() {
                    // Clearing can be undone stroke by stroke: the strokes move onto the redo pile, newest last.
                    // Rust: drain(..).rev() empties the Vec, yielding its strokes newest first.
                    let cleared: Vec<Stroke> = d.strokes.drain(..).rev().collect();
                    d.redo.extend(cleared);
                }
            });
            canvas(ui, d, 420.0);
            ui.label(RichText::new("Draw one creature, side or front on. Rough lines are fine.").weak().small());
        });
        ui.add_space(12.0);
        // --- Right: description, painter, results ---
        ui.vertical(|ui| {
            ui.set_width(440.0);
            ui.label(RichText::new("Describe them (optional)").strong());
            ui.add(
                egui::TextEdit::multiline(&mut d.description)
                    .hint_text("e.g. feathered, four-armed, with tusks and a long striped tail")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.label("Follow my lines");
                ui.add(egui::Slider::new(&mut d.follow, 0.35..=1.3).show_value(false))
                    .on_hover_text("Loose: the painter takes liberties. Strict: it traces your lines closely.");
                ui.label(RichText::new(match d.follow {
                    f if f < 0.6 => "loosely",
                    f if f < 0.95 => "closely",
                    _ => "strictly",
                }).weak());
            });
            ui.add_space(4.0);
            // Quick check for the buttons (rendering the sketch to be sure happens on click).
            let has_ink = d.strokes.iter().any(|s| !s.erase);
            let busy = d.job.is_some();
            ui.horizontal(|ui| {
                let ready = matches!(status, Status::Ready(_));
                let label = if d.variants.iter().any(|v| v.painted) { "Paint 4 more" } else { "Paint 4 portraits" };
                if ui.add_enabled(has_ink && ready && !busy, egui::Button::new(RichText::new(label).strong())).clicked() {
                    paint = true;
                }
                if ui.add_enabled(has_ink && !busy, egui::Button::new("Use my sketch as is")).clicked() {
                    use_sketch = true;
                }
            });
            // What the painter is up to.
            match &status {
                Status::Off => {}
                Status::Loading(msg) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(format!("Waking the painter: {msg}…")).weak());
                    });
                }
                Status::Ready(device) => {
                    ui.label(RichText::new(format!("Painter ready · {device}")).weak().small());
                }
                Status::Failed(e) => {
                    ui.colored_label(Color32::from_rgb(235, 170, 110), format!("The painter is unavailable: {e}"));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("You can still use your sketch as is.").weak());
                        if ui.small_button("Try again").clicked() {
                            retry = true;
                        }
                    });
                }
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Painting four portraits (about 15 seconds)…");
                });
            }
            if let Some(e) = &d.error {
                ui.colored_label(Color32::from_rgb(255, 140, 110), e);
            }
            ui.add_space(6.0);
            // The portraits, two by two; click one to choose it.
            if !d.variants.is_empty() {
                ui.label(RichText::new("Choose a portrait").strong());
                let side = 212.0;
                // Rust: chunks(2) walks the variants in pairs; enumerate numbers the rows.
                let count = d.variants.len();
                for row in 0..count.div_ceil(2) {
                    ui.horizontal(|ui| {
                        for k in row * 2..(row * 2 + 2).min(count) {
                            let v = &d.variants[k];
                            let selected = d.chosen == Some(k);
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                            let p = ui.painter_at(rect);
                            p.image(v.tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            // A gold frame on the chosen one, a faint one on hover.
                            let frame = if selected {
                                egui::Stroke::new(3.0, Color32::from_rgb(232, 190, 80))
                            } else if resp.hovered() {
                                egui::Stroke::new(1.5, Color32::from_gray(200))
                            } else {
                                egui::Stroke::new(1.0, Color32::from_gray(80))
                            };
                            p.rect_stroke(rect, 2.0, frame, egui::StrokeKind::Inside);
                            if v.cut.is_none() {
                                p.text(rect.left_bottom() + Vec2::new(6.0, -6.0), egui::Align2::LEFT_BOTTOM, "no clear creature", egui::FontId::proportional(11.0), Color32::from_rgb(160, 60, 40));
                            }
                            if resp.clicked() {
                                d.chosen = Some(k);
                            }
                        }
                    });
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_go = d.chosen.is_some_and(|k| d.variants[k].cut.is_some());
                if ui.add_enabled(can_go, egui::Button::new(RichText::new("Next: their nature ▶").strong())).clicked() {
                    d.step = Step::Nature;
                }
                if d.chosen.is_some() && !can_go {
                    ui.label(RichText::new("That one has no clear creature to cut out for the map.").weak().small());
                }
            });
        });
    });
    // Ctrl+Z / Ctrl+Shift+Z anywhere in the window (unless typing).
    if !ui.ctx().egui_wants_keyboard_input() {
        let (z, shift) = ui.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::Z), i.modifiers.shift));
        if z {
            if shift { redo(d) } else { undo(d) }
        }
    }
    if retry {
        // Rust: `*painter = Default::default()` drops the old Painter (stopping its process) and puts a fresh one in its place.
        *painter = Default::default();
        painter.ensure_started();
    }
    if paint {
        start_painting(d, painter);
    } else if use_sketch {
        use_sketch_as_portrait(ui.ctx(), d);
    }
}

// Renders the strokes and keeps the PNG for the portrait request and the save.
// Returns the greyscale pixels, or None (with an error shown) if the paper is blank.
fn render_sketch(d: &mut Designer) -> Option<Vec<u8>> {
    let gray = sketch::rasterize(&d.strokes, SKETCH_PX);
    if !sketch::has_ink(&gray) {
        d.error = Some("Draw something first".into());
        return None;
    }
    d.sketch_png = sketch::encode_png(&gray, SKETCH_PX, SKETCH_PX, 1);
    d.error = None;
    Some(gray)
}

/// Sends the current sketch to the painter for four portraits.
pub fn start_painting(d: &mut Designer, painter: &crate::painter::Painter) {
    if d.job.is_some() || render_sketch(d).is_none() {
        return;
    }
    d.job = Some(painter.generate(painter::Request {
        sketch: painter::b64(&d.sketch_png),
        description: d.description.trim().to_string(),
        follow: d.follow,
        seed: d.seed,
        count: 4,
        steps: 20,
    }));
    // Rust: wrapping_add avoids an overflow panic if the seed is near u32::MAX.
    d.seed = d.seed.wrapping_add(4);
}

// Without the AI: the sketch itself, inked on paper, becomes the only portrait.
fn use_sketch_as_portrait(ctx: &egui::Context, d: &mut Designer) {
    let Some(gray) = render_sketch(d) else { return };
    let rgba = sketch::sketch_portrait(&gray, SKETCH_PX);
    let png = sketch::encode_png(&rgba, SKETCH_PX, SKETCH_PX, 4);
    if let Some(v) = make_variant(ctx, "variant-sketch", png, false) {
        d.variants = vec![v];
        d.chosen = Some(0);
    }
}

/// A ready-made sketch for the scripted demo: an upright, long-armed creature with a tail.
pub fn demo_sketch(d: &mut Designer) {
    // Rust: a nested array of point lists in 512-pixel units, converted to 0–1 canvas coordinates below.
    let lines: [&[[f32; 2]]; 7] = [
        &[[300.0, 120.0], [330.0, 130.0], [300.0, 140.0]],
        &[[206.0, 190.0], [150.0, 270.0], [140.0, 330.0]],
        &[[306.0, 190.0], [360.0, 260.0], [372.0, 320.0]],
        &[[226.0, 320.0], [210.0, 400.0], [200.0, 460.0], [170.0, 470.0]],
        &[[286.0, 320.0], [300.0, 400.0], [310.0, 460.0], [340.0, 470.0]],
        &[[200.0, 290.0], [130.0, 330.0], [90.0, 300.0]],
        &[[239.0, 107.0]],
    ];
    // Ellipses (centre, radii) for the head and body, as closed polylines.
    let ellipse = |cx: f32, cy: f32, rx: f32, ry: f32| -> Vec<[f32; 2]> {
        (0..=48).map(|k| {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            [(cx + rx * a.cos()) / 512.0, (cy + ry * a.sin()) / 512.0]
        }).collect()
    };
    d.strokes = vec![
        Stroke { pts: ellipse(256.0, 115.0, 50.0, 45.0), width: 0.012, erase: false },
        Stroke { pts: ellipse(256.0, 245.0, 60.0, 85.0), width: 0.012, erase: false },
    ];
    for l in lines {
        d.strokes.push(Stroke { pts: l.iter().map(|p| [p[0] / 512.0, p[1] / 512.0]).collect(), width: 0.012, erase: false });
    }
}

// The drawing surface: cream paper, ink strokes, and a pen-sized cursor.
fn canvas(ui: &mut egui::Ui, d: &mut Designer, side: f32) {
    let (resp, p) = ui.allocate_painter(Vec2::splat(side), Sense::click_and_drag());
    let rect = resp.rect;
    let paper = Color32::from_rgb(sketch::PAPER[0], sketch::PAPER[1], sketch::PAPER[2]);
    p.rect_filled(rect, 2.0, paper);
    // Screen ↔ canvas (0–1) coordinates.
    // Rust: two small closures capturing `rect` by reference; both are Fn, so they can be called many times.
    let to_canvas = |q: Pos2| [((q.x - rect.left()) / side).clamp(0.0, 1.0), ((q.y - rect.top()) / side).clamp(0.0, 1.0)];
    let to_screen = |c: [f32; 2]| Pos2::new(rect.left() + c[0] * side, rect.top() + c[1] * side);

    // Input: a drag draws a stroke, a click makes a dot.
    if let Some(pos) = resp.interact_pointer_pos() {
        let c = to_canvas(pos);
        if resp.drag_started() || (d.current.is_none() && resp.dragged()) {
            d.current = Some(Stroke { pts: vec![c], width: d.pen * if d.eraser { 3.0 } else { 1.0 }, erase: d.eraser });
        } else if resp.dragged() {
            // Rust: `if let Some(s) = d.current.as_mut()` gets a &mut Stroke inside the Option to extend it.
            if let Some(s) = d.current.as_mut() {
                let last = *s.pts.last().unwrap();
                // Skip points closer than a pixel or so to the last one.
                if (c[0] - last[0]).hypot(c[1] - last[1]) > 0.002 {
                    s.pts.push(c);
                }
            }
        }
        if resp.clicked() {
            d.strokes.push(Stroke { pts: vec![c], width: d.pen * if d.eraser { 3.0 } else { 1.0 }, erase: d.eraser });
            d.redo.clear();
        }
    }
    if resp.drag_stopped() {
        // Rust: Option::take() moves the finished stroke out, leaving None for the next one.
        if let Some(s) = d.current.take() {
            d.strokes.push(s);
            d.redo.clear();
        }
    }

    // Draw every stroke in order (eraser strokes in paper colour, so later ink shows on top).
    let ink = Color32::from_rgb(40, 30, 24);
    // Rust: `chain` appends the in-progress stroke (if any) after the finished ones; `iter()` on an Option yields 0 or 1 items.
    for s in d.strokes.iter().chain(d.current.iter()) {
        let col = if s.erase { paper } else { ink };
        let w = (s.width * side).max(1.0);
        let pts: Vec<Pos2> = s.pts.iter().map(|&c| to_screen(c)).collect();
        // Round caps and joins: a dot at every point, lines between them.
        for q in &pts {
            p.circle_filled(*q, w / 2.0, col);
        }
        if pts.len() > 1 {
            p.add(egui::Shape::line(pts, egui::Stroke::new(w, col)));
        }
    }
    // The pen's footprint under the cursor.
    if let Some(h) = resp.hover_pos() {
        let w = d.pen * side * if d.eraser { 3.0 } else { 1.0 };
        p.circle_stroke(h, (w / 2.0).max(1.5), egui::Stroke::new(1.0, Color32::from_gray(120)));
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    p.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
}

fn undo(d: &mut Designer) {
    // Rust: `if let Some(s) = d.strokes.pop()` removes the newest stroke only if there is one.
    if let Some(s) = d.strokes.pop() {
        d.redo.push(s);
    }
}

fn redo(d: &mut Designer) {
    if let Some(s) = d.redo.pop() {
        d.strokes.push(s);
    }
}

// Page 2: name, words and traits, with the portrait and the map icon beside them.
fn nature_step(ui: &mut egui::Ui, game: &mut Game) {
    let Game { designer: d, life, .. } = game;
    // Rust: `let Some(b) = life.as_ref() else { ... }` — nothing to do without a biosphere.
    let Some(b) = life.as_ref() else { return };
    let Some(v) = d.chosen.and_then(|k| d.variants.get(k)) else {
        d.step = Step::Draw;
        return;
    };
    if !d.traits_ready {
        d.traits = people::suggested_traits(&b.env, &d.homes);
        d.traits_ready = true;
    }
    if d.name.trim().is_empty() {
        // A suggestion; the player can type over it.
        let mut rng = worldgen::rng::Rng::new(d.seed as u64 ^ 0xA11CE);
        d.name = worldgen::names::base_name(&mut rng);
    }
    // The creature's colour (for range maps and swatches) comes from the portrait.
    if let Some(c) = &v.cut {
        d.traits.color = c.color;
    }
    let mut back = false;
    let mut next = false;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(300.0), Sense::hover());
            ui.painter().image(v.tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            ui.add_space(6.0);
            ui.label(RichText::new("On the map").weak());
            // The icon on a patch of grassland, as it will appear among the herds.
            if let (Some(icon), Some(c)) = (&v.icon_tex, &v.cut) {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(300.0, 64.0), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 4.0, Color32::from_rgb(92, 118, 70));
                let h = 40.0;
                let w = h * c.w as f32 / c.h.max(1) as f32;
                for (k, dx) in [-60.0f32, 0.0, 60.0].into_iter().enumerate() {
                    let at = rect.center() + Vec2::new(dx, if k == 1 { -4.0 } else { 4.0 });
                    let r = Rect::from_center_size(at, Vec2::new(w, h));
                    p.image(icon.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("Name").strong());
            ui.add(egui::TextEdit::singleline(&mut d.name).hint_text("What are they called?").desired_width(f32::INFINITY));
            ui.label(RichText::new("Description").strong());
            ui.add(egui::TextEdit::multiline(&mut d.description).desired_rows(2).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            ui.label(RichText::new("Their nature").strong());
            let t = &mut d.traits;
            egui::Grid::new("people-traits").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Body mass");
                ui.add(egui::Slider::new(&mut t.mass_kg, 2.0..=400.0).logarithmic(true).suffix(" kg").fixed_decimals(0));
                ui.end_row();
                ui.label("Diet");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("plants").weak().small());
                    ui.add(egui::Slider::new(&mut t.carnivory, 0.0..=1.0).show_value(false));
                    ui.label(RichText::new("meat").weak().small());
                });
                ui.end_row();
                ui.label("Favourite warmth");
                ui.add(egui::Slider::new(&mut t.temp_opt, -15.0..=35.0).suffix(" °C").fixed_decimals(0));
                ui.end_row();
                ui.label("Hardiness");
                ui.add(egui::Slider::new(&mut t.temp_tol, 3.0..=14.0).show_value(false))
                    .on_hover_text("How far from their favourite climate they can live");
                ui.end_row();
                ui.label("Rainfall");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("dry").weak().small());
                    ui.add(egui::Slider::new(&mut t.moist_opt, 0.0..=1.0).show_value(false));
                    ui.label(RichText::new("wet").weak().small());
                });
                ui.end_row();
                ui.label("Habitat");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("open").weak().small());
                    ui.add(egui::Slider::new(&mut t.forest, 0.0..=1.0).show_value(false));
                    ui.label(RichText::new("forest").weak().small());
                });
                ui.end_row();
                ui.label("Bands");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("loners").weak().small());
                    ui.add(egui::Slider::new(&mut t.sociality, 0.0..=1.0).show_value(false));
                    ui.label(RichText::new("big").weak().small());
                });
                ui.end_row();
                ui.label("Temperament");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("gentle").weak().small());
                    ui.add(egui::Slider::new(&mut t.temperament, 0.0..=1.0).show_value(false));
                    ui.label(RichText::new("fierce").weak().small());
                });
                ui.end_row();
                ui.label("Wings");
                ui.checkbox(&mut t.flight, "They can fly").on_hover_text("Fliers cross seas but can't weigh more than 15 kg");
                ui.end_row();
            });
            if t.flight {
                t.mass_kg = t.mass_kg.min(15.0);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("◀ Back to the drawing").clicked() {
                    back = true;
                }
                if ui.add_enabled(!d.name.trim().is_empty(), egui::Button::new(RichText::new("Next: choose homelands ▶").strong())).clicked() {
                    next = true;
                }
            });
        });
    });
    if back {
        d.step = Step::Draw;
    }
    if next {
        d.step = Step::Homelands;
    }
}

/// While choosing homelands: a small panel, and the map takes the clicks.
fn homelands_panel(ctx: &egui::Context, game: &mut Game, now: f64) {
    let Some(b) = game.life.as_ref() else { return };
    let d = &mut game.designer;
    let mut remove: Option<usize> = None;
    let mut back = false;
    let mut go = false;
    let mut suit = false;
    egui::Window::new(RichText::new("Choose homelands").font(crate::fonts::font(crate::fonts::ROMAN, 16.0)))
        .id(egui::Id::new("homelands"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::LEFT_TOP, [12.0, 48.0])
        .show(ctx, |ui| {
            ui.set_width(270.0);
            ui.label(format!("Click land on the map to settle bands of the {} there.", d.name.trim()));
            ui.label(RichText::new("Choose as many places as you like, on any continents. Click a marker again to remove it.").weak().small());
            ui.separator();
            if d.homes.is_empty() {
                ui.label(RichText::new("No homelands yet.").weak());
            }
            for (k, &r) in d.homes.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}.", k + 1)).strong());
                    let fit = d.traits.suitability(&b.env, r);
                    ui.label(b.place_name(r)).on_hover_text(format!("{:.0} °C here", b.env.temp[r]));
                    ui.label(RichText::new(fit_words(fit)).small().color(fit_color(fit)));
                    if ui.small_button("Remove").clicked() {
                        remove = Some(k);
                    }
                });
            }
            if !d.homes.is_empty() {
                let fit = people::fit(&b.env, &d.homes, &d.traits);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("They would find these lands");
                    ui.label(RichText::new(fit_words(fit)).strong().color(fit_color(fit)));
                });
                // Offer to adapt them only when that would actually help.
                // Rust: `let mut t = d.traits;` copies the traits (Traits is Copy), so trying the change leaves the real ones alone.
                let mut t = d.traits;
                people::suit_to(&b.env, &d.homes, &mut t);
                if people::fit(&b.env, &d.homes, &t) > fit + 0.05
                    && ui.button("Suit them to these lands").on_hover_text("Sets their favourite climate and habitat to these places").clicked()
                {
                    suit = true;
                }
                if fit < 0.35 && d.homes.len() > 1 {
                    ui.label(RichText::new("These lands differ a lot. A hardier people (see Their nature) copes better with all of them.").weak().small());
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("◀ Back").clicked() {
                    back = true;
                }
                if ui.add_enabled(!d.homes.is_empty(), egui::Button::new(RichText::new("Bring them forth").strong())).clicked() {
                    go = true;
                }
            });
            if let Some(e) = &d.error {
                ui.colored_label(Color32::from_rgb(255, 140, 110), e);
            }
        });
    if let Some(k) = remove {
        d.homes.remove(k);
    }
    if suit {
        people::suit_to(&b.env, &d.homes, &mut d.traits);
    }
    if back {
        d.step = Step::Nature;
    }
    if go {
        bring_forth(game, now);
    }
}

fn fit_words(fit: f32) -> &'static str {
    match fit {
        f if f >= 0.6 => "welcoming",
        f if f >= 0.35 => "bearable",
        _ => "harsh",
    }
}

fn fit_color(fit: f32) -> Color32 {
    match fit {
        f if f >= 0.6 => Color32::from_rgb(140, 210, 120),
        f if f >= 0.35 => Color32::from_rgb(230, 200, 110),
        _ => Color32::from_rgb(240, 130, 100),
    }
}

/// Whether map clicks currently choose homelands.
pub fn placing(d: &Designer) -> bool {
    d.open && d.step == Step::Homelands
}

/// A click on world cell (`x`, `y`) while choosing homelands: adds the region
/// under it, or removes it if it's already chosen. Returns a message if the
/// spot can't be used.
// Rust: taking two separate borrows (the biosphere and the designer) rather than all of Game lets the map view call this while it still holds a borrow of the world.
pub fn toggle_home(life: Option<&life::Biosphere>, d: &mut Designer, x: usize, y: usize) -> Option<&'static str> {
    let b = life?;
    let r = b.env.region_of(x, y);
    // Rust: `position` gives the index of a matching element, if any.
    if let Some(k) = d.homes.iter().position(|&h| h == r) {
        d.homes.remove(k);
        return None;
    }
    if b.env.capacity[r] <= 0.0 {
        return Some("Nothing can live there");
    }
    d.homes.push(r);
    None
}

/// Markers on the map for the chosen homelands: numbered gold rings.
pub fn draw_homes(p: &egui::Painter, game: &Game, xf: crate::herds::ViewXf, map_w: f32) {
    if !placing(&game.designer) {
        return;
    }
    let Some(b) = game.life.as_ref() else { return };
    let c = b.env.cell as f32;
    for (k, &r) in game.designer.homes.iter().enumerate() {
        let (rx, ry) = life::env::rxy(r);
        let (x, y) = (rx as f32 * c + c / 2.0, ry as f32 * c + c / 2.0);
        // Draw the copy of the marker nearest the view centre (the map wraps east–west).
        let x = x + ((xf.cx - x) / map_w).round() * map_w;
        let at = xf.to_screen(x, y);
        let radius = (c * xf.zoom * 0.5).clamp(9.0, 40.0);
        p.circle_filled(at, radius, Color32::from_rgba_unmultiplied(255, 214, 90, 50));
        p.circle_stroke(at, radius, egui::Stroke::new(2.5, Color32::from_rgb(255, 214, 90)));
        p.circle_stroke(at, radius + 1.5, egui::Stroke::new(1.0, Color32::from_black_alpha(160)));
        p.text(at, egui::Align2::CENTER_CENTER, format!("{}", k + 1), crate::fonts::font(crate::fonts::ROMAN, 15.0), Color32::from_rgb(40, 28, 10));
    }
}

/// For the scripted demo: the most fertile region on each of the `n` biggest landmasses.
pub fn demo_homelands(b: &life::Biosphere, n: usize) -> Vec<usize> {
    let mut by_land: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for r in 0..life::env::COUNT {
        if b.env.capacity[r] > 0.0 && b.env.landmass[r] != worldgen::NO_FEATURE {
            by_land.entry(b.env.landmass[r]).or_default().push(r);
        }
    }
    let mut lands: Vec<Vec<usize>> = by_land.into_values().collect();
    lands.sort_by_key(|v| std::cmp::Reverse(v.len()));
    lands
        .iter()
        .take(n)
        .filter_map(|v| v.iter().copied().max_by(|&x, &y| b.env.capacity[x].total_cmp(&b.env.capacity[y])))
        .collect()
}

/// Places the people in the world and closes the designer.
pub fn bring_forth(game: &mut Game, now: f64) {
    let d = &mut game.designer;
    let Some(v) = d.chosen.and_then(|k| d.variants.get(k)) else { return };
    let Some(cut) = &v.cut else { return };
    let record = People {
        description: d.description.trim().to_string(),
        sketch_png: d.sketch_png.clone(),
        portrait_png: v.png.clone(),
        icon_png: sketch::encode_png(&cut.rgba, cut.w, cut.h, 4),
        painted: v.painted,
        homelands: Vec::new(),
    };
    let name = d.name.trim().to_string();
    let traits = d.traits;
    let homes = d.homes.clone();
    let Some(b) = game.life.as_mut() else { return };
    match b.bring_forth(&name, traits, record, &homes) {
        Ok(id) => {
            // Start afresh next time (the people now live in the world).
            game.designer = Designer::default();
            game.select_species(Some(id));
            let (rx, ry) = life::env::rxy(homes[0]);
            let c = game.life.as_ref().map_or(1, |b| b.env.cell) as u32;
            game.center_on = Some((rx as u32 * c + c / 2, ry as u32 * c + c / 2));
            game.toast(format!("The {name} walk the earth"), now);
        }
        Err(e) => game.designer.error = Some(format!("Can't place them: {e}")),
    }
}
