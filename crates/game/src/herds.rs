//! Animated herds and flocks drawn on the map when zoomed in.
//!
//! Purely visual: the simulation tracks population densities per region, and
//! this module draws the most abundant species of each visible region as a
//! little group of animals wandering around a spot on land. Positions come
//! from a hash of (region, species) plus smooth wobbles over time, so herds
//! drift about without any per-animal state.

use bevy_egui::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use life::env::{RH, ridx};
use crate::designer::PeopleArt;
// Rust: TAU is 2π (a full turn in radians), a ready-made constant more precise than typing 6.28.
use std::f32::consts::TAU;
use life::{Biosphere, Diet, Traits};
use worldgen::World;

/// Herds appear once a region is at least this many screen points across.
pub const MIN_REGION_PX: f32 = 60.0;

// A well-mixed 64-bit hash (SplitMix64's finaliser), for stable per-herd randomness.
// Rust: `mut z` makes the parameter a mutable local copy; wrapping_add/wrapping_mul wrap on overflow instead of panicking.
fn hash(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// A hash turned into a float in [0, 1).
fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The map view's mapping from world cells to the screen.
// Rust: a small Copy struct bundles values that are always passed together, instead of six separate arguments.
#[derive(Clone, Copy)]
pub struct ViewXf {
    pub cx: f32,
    pub cy: f32,
    pub zoom: f32,
    pub rect: Rect,
}

impl ViewXf {
    /// Screen position of world-cell coordinates (`x` may lie outside the map; it is not wrapped).
    // Rust: `pub fn` makes the method callable from other modules (methods are private by default).
    pub fn to_screen(self, x: f32, y: f32) -> Pos2 {
        self.rect.center() + Vec2::new((x - self.cx) * self.zoom, (y - self.cy) * self.zoom)
    }
}

/// Draws herds for the visible regions and records where each was drawn
/// (screen centre, radius, species) in `hits`, for clicking and hovering.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &Painter,
    world: &World,
    life: &Biosphere,
    xf: ViewXf,
    t: f64,
    selected: Option<u32>,
    art: Option<&PeopleArt>,
    hits: &mut Vec<(Pos2, f32, u32)>,
) {
    hits.clear();
    let env = &life.env;
    if !env.is_ready() {
        return;
    }
    let c = env.cell as f32;
    let region_px = c * xf.zoom;
    if region_px < MIN_REGION_PX {
        return;
    }
    // More species per region when zoomed in further.
    let per_region = if region_px >= 260.0 {
        3
    } else if region_px >= 140.0 {
        2
    } else {
        1
    };
    // Rust: shadowing `painter` with a clipped copy so nothing spills outside the map.
    let painter = painter.with_clip_rect(xf.rect);
    let g = world.grid;
    // Visible region columns (unwrapped, so screen positions stay continuous across the date line) and rows.
    let half_w = xf.rect.width() / 2.0 / xf.zoom;
    let half_h = xf.rect.height() / 2.0 / xf.zoom;
    let rx0 = ((xf.cx - half_w) / c).floor() as isize - 1;
    let rx1 = ((xf.cx + half_w) / c).floor() as isize + 1;
    let ry0 = ((xf.cy - half_h) / c).floor().max(0.0) as usize;
    let ry1 = (((xf.cy + half_h) / c).floor() as usize + 1).min(RH - 1);
    let size_k = (region_px / 120.0).clamp(0.6, 1.6);
    // Rust: `as f32` from f64 loses precision, which is fine for animation phases.
    let tf = t as f32;
    for ry in ry0..=ry1 {
        for rxu in rx0..=rx1 {
            let r = ridx(rxu, ry);
            let cells = &env.land_cells[r];
            if cells.is_empty() {
                continue;
            }
            // Wrapped column, and the offset (in cells) from the wrapped to the on-screen copy.
            let rxw = r % life::env::RW;
            let shift = (rxu - rxw as isize) as f32 * c;
            let mut show = life.top_at(r, per_region);
            // Always show the selected species and the player's people where they live.
            // Rust: `art.map(|a| a.id)` is the people's id if there is art for them; chaining two Options with into_iter() walks whichever are Some.
            for always in selected.into_iter().chain(art.map(|a| a.id)) {
                // Rust: iter().any() checks membership; push only if it isn't already listed.
                if !show.iter().any(|(id, _)| *id == always) && life.present(&life.species[always as usize], r) {
                    show.push((always, life.species[always as usize].pop[r]));
                }
            }
            for (id, dens) in show {
                let s = &life.species[id as usize];
                let tr = &s.traits;
                let h = hash((r as u64) << 32 | id as u64);
                // Home spot: a land cell of this region chosen by the hash.
                let home = cells[(h % cells.len() as u64) as usize] as usize;
                let (hx, hy) = g.xy(home);
                let (ax, ay) = (hx as f32 + 0.5 + shift, hy as f32 + 0.5);
                // Wander smoothly around home; bigger animals amble more slowly.
                let speed = 0.12 / (1.0 + 0.3 * (tr.mass_kg + 1.0).log10());
                let (p1, p2, p3) = (unit(h) * TAU, unit(hash(h)) * TAU, unit(hash(h ^ 1)) * TAU);
                let amp = c * 0.22;
                let mut ox = ((tf * speed + p1).sin() + 0.3 * (tf * speed * 2.3 + p2).sin()) * amp;
                let mut oy = (tf * speed * 0.8 + p3).cos() * amp * 0.6;
                // Stay on land: pull back toward home if the wander would put the herd in water.
                for _ in 0..3 {
                    let wx = g.wrap_x((ax + ox).floor() as isize);
                    let wy = ((ay + oy).floor().max(0.0) as usize).min(g.height - 1);
                    if !world.is_water(g.idx(wx, wy)) {
                        break;
                    }
                    ox *= 0.5;
                    oy *= 0.5;
                }
                let centre = xf.to_screen(ax + ox, ay + oy);
                if !xf.rect.expand(40.0).contains(centre) {
                    continue;
                }
                // Facing follows the direction of travel (the derivative of the sine wobble).
                let face = if (tf * speed + p1).cos() >= 0.0 { 1.0 } else { -1.0 };
                // How many animals: social species gather in bigger groups, sparse populations in smaller.
                let dens_land = dens / env.land[r].max(0.01);
                let mut n = 1 + (tr.sociality * 3.0).round() as usize;
                if dens_land < 0.02 {
                    n = n.min(2);
                }
                // Birds are drawn larger than life so their wings read at map scale.
                let base = if tr.flight { 11.0 } else { 6.0 };
                let size = (base + 3.5 * (tr.mass_kg + 1.0).log10()).clamp(5.0, 22.0) * size_k;
                let spacing = size * 0.95;
                let col = Color32::from_rgb(tr.color[0], tr.color[1], tr.color[2]);
                let dark = darker(col);
                // The player's people are drawn with the icon cut from their portrait.
                // Rust: `art.filter(|a| a.id == id)` keeps the art only if this herd is the people.
                let icon = art.filter(|a| a.id == id);
                for k in 0..n {
                    // Animals placed on a sunflower spiral around the herd centre (the golden angle, ~137.5°).
                    let a = k as f32 * 2.399_963 + p1;
                    let rad = (k as f32).sqrt() * spacing;
                    let mut at = centre + Vec2::new(a.cos() * rad, a.sin() * rad * 0.6);
                    if let Some(art) = icon {
                        if tr.flight {
                            let ph = tf * 1.4 + k as f32 * 0.9 + p2;
                            at += Vec2::new(ph.cos() * size * 0.8, ph.sin() * size * 0.4 - size * 0.3);
                        }
                        // A little bob as they walk.
                        let bob = (tf * 6.0 + k as f32 * 1.3).sin().abs() * size * 0.08;
                        person(&painter, art, at - Vec2::new(0.0, bob), size * 1.9, face);
                    } else if tr.flight {
                        // Birds circle above their spot.
                        let ph = tf * 1.4 + k as f32 * 0.9 + p2;
                        at += Vec2::new(ph.cos() * size * 0.8, ph.sin() * size * 0.4 - size * 0.3);
                        let flap = (tf * 9.0 + k as f32 * 1.7).sin();
                        bird(&painter, at, size, col, dark, flap);
                    } else {
                        let step = tf * 7.0 + k as f32 * 1.3;
                        // Rust: `face` is copied into the call; floats are Copy.
                        animal(&painter, at, size, face, col, dark, step, tr);
                    }
                }
                let radius = (n as f32).sqrt() * spacing + size * 0.6;
                if selected == Some(id) {
                    // A small gold marker above each herd of the selected species.
                    let tip = centre + Vec2::new(0.0, -radius - 2.0);
                    let pts = vec![tip, tip + Vec2::new(-5.0, -8.0), tip + Vec2::new(5.0, -8.0)];
                    painter.add(Shape::convex_polygon(pts, Color32::from_rgb(255, 214, 64), Stroke::new(1.0, Color32::BLACK)));
                }
                hits.push((centre, radius, id));
            }
        }
    }
}

// Darker shade of a colour, for outlines and legs.
fn darker(c: Color32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * 0.45) as u8, (c.g() as f32 * 0.45) as u8, (c.b() as f32 * 0.45) as u8)
}

/// A walking animal facing left (`face` = -1) or right (+1), drawn from its traits:
/// tiny ones scurry legless, carnivores get pointed ears, big docile grazers horns.
#[allow(clippy::too_many_arguments)]
pub fn animal(p: &Painter, at: Pos2, s: f32, face: f32, col: Color32, dark: Color32, step: f32, tr: &Traits) {
    let outline = Stroke::new(1.0, dark);
    let tiny = tr.mass_kg < 1.0;
    if !tiny {
        // Legs behind the body, swinging in pairs.
        let w = (0.09 * s).max(1.0);
        // Rust: iterating over an array of (offset, phase) tuples.
        for (i, dx) in [-0.30f32, -0.16, 0.16, 0.30].into_iter().enumerate() {
            let swing = (step + i as f32 * std::f32::consts::PI).sin() * 0.08 * s;
            let top = at + Vec2::new(dx * s, 0.08 * s);
            let foot = at + Vec2::new(dx * s + swing, 0.42 * s);
            p.line_segment([top, foot], Stroke::new(w, dark));
        }
    }
    // Tail.
    let tail0 = at + Vec2::new(-face * 0.40 * s, -0.04 * s);
    let tail1 = at + Vec2::new(-face * (if tiny { 0.75 } else { 0.58 }) * s, if tiny { 0.02 * s } else { 0.12 * s });
    p.line_segment([tail0, tail1], Stroke::new((0.06 * s).max(1.0), dark));
    // Body.
    let body_r = if tiny { Vec2::new(0.36 * s, 0.2 * s) } else { Vec2::new(0.42 * s, 0.22 * s) };
    p.add(Shape::ellipse_filled(at, body_r, col));
    p.add(Shape::ellipse_stroke(at, body_r, outline));
    // Head, forward and a little up.
    let head = at + Vec2::new(face * if tiny { 0.36 } else { 0.46 } * s, -0.17 * s);
    let head_r = if tr.diet() == Diet::Carnivore { 0.17 * s } else { 0.15 * s };
    if tr.diet() == Diet::Carnivore && !tiny {
        // Pointed ears.
        let e = head_r;
        let ear = |dx: f32| {
            vec![
                head + Vec2::new(dx - 0.35 * e, -0.6 * e),
                head + Vec2::new(dx, -1.5 * e),
                head + Vec2::new(dx + 0.35 * e, -0.6 * e),
            ]
        };
        // Rust: Shape::convex_polygon takes ownership of the Vec of points.
        p.add(Shape::convex_polygon(ear(-0.45 * e), dark, Stroke::NONE));
        p.add(Shape::convex_polygon(ear(0.45 * e), dark, Stroke::NONE));
    } else if tr.diet() == Diet::Herbivore && tr.mass_kg > 40.0 && tr.temperament > 0.4 {
        // Horns sweeping back.
        let base = head + Vec2::new(0.0, -0.8 * head_r);
        let tip = base + Vec2::new(-face * 0.22 * s, -0.22 * s);
        p.line_segment([base, tip], Stroke::new((0.06 * s).max(1.0), Color32::from_rgb(235, 225, 200)));
    }
    p.circle_filled(head, head_r, col);
    p.circle_stroke(head, head_r, outline);
}

/// One of the player's people: their icon standing on a soft shadow, facing
/// left (`face` = -1) or right (+1). `h` is the icon's height on screen.
pub fn person(p: &Painter, art: &PeopleArt, feet: Pos2, h: f32, face: f32) {
    let w = h * art.icon_aspect;
    p.add(Shape::ellipse_filled(feet + Vec2::new(0.0, h * 0.04), Vec2::new(w * 0.32, h * 0.07), Color32::from_black_alpha(70)));
    let rect = Rect::from_min_max(feet - Vec2::new(w / 2.0, h * 0.92), feet + Vec2::new(w / 2.0, h * 0.08));
    // Mirroring is done by swapping the texture's left and right edges.
    let uv = if face >= 0.0 {
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0))
    } else {
        Rect::from_min_max(Pos2::new(1.0, 0.0), Pos2::new(0.0, 1.0))
    };
    p.image(art.icon.id(), rect, uv, Color32::WHITE);
}

/// A bird in flight: two wings in a "V" whose tips rise and fall with `flap` (-1 to 1).
pub fn bird(p: &Painter, at: Pos2, s: f32, col: Color32, dark: Color32, flap: f32) {
    let w = (0.13 * s).max(1.4);
    let lift = 0.28 * s * flap;
    let l = at + Vec2::new(-0.6 * s, -lift);
    let r = at + Vec2::new(0.6 * s, -lift);
    // Outline first (thicker, dark), then the coloured wings on top.
    for (stroke_w, c) in [(w + 1.5, dark), (w, col)] {
        p.line_segment([l, at], Stroke::new(stroke_w, c));
        p.line_segment([at, r], Stroke::new(stroke_w, c));
    }
    p.circle_filled(at, 0.13 * s, dark);
}

/// The herd under `pos` (from last frame's drawing), if any; nearest centre wins.
pub fn hit(hits: &[(Pos2, f32, u32)], pos: Pos2) -> Option<u32> {
    hits.iter()
        .filter(|(c, r, _)| c.distance(pos) <= *r)
        // Rust: min_by with total_cmp on distances; floats need an explicit total order to compare.
        .min_by(|a, b| a.0.distance(pos).total_cmp(&b.0.distance(pos)))
        .map(|(_, _, id)| *id)
}
