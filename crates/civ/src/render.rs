//! Rasterises civilisation onto the map as transparent RGBA overlays:
//! polities in atlas style for the political map, and map modes for
//! technology, cultures, population and who knows a technique.

use crate::tech::Technique;
use crate::territory::Territory;
use crate::{Civ, NONE};
use life::env::{RH, ridx};
use life::render::Legend;
use rayon::prelude::*;
use worldgen::render::Warp;
use worldgen::{Grid, World};

/// Draws polities for the political map, at `w` × `h` pixels (`s` pixels
/// per world cell): a soft tint of each polity's colour, a stronger band just
/// inside its border, and an ink border line. `water` is the raster's water
/// mask at the same size, so colours stop at the coast.
pub fn polities(grid: &Grid, t: &Territory, warp: &Warp, water: &[bool], w: usize, h: usize, s: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    if water.len() != w * h || t.owner.len() != grid.len() {
        return out;
    }
    // 1. Which polity each pixel belongs to: of the four cells around it (looked up through the
    // coastline's wiggle), the polity with the most weight. Borders then cut smoothly across
    // cells instead of stepping along their edges.
    let mut own = vec![NONE; w * h];
    own.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        for px in 0..w {
            if water[py * w + px] {
                continue;
            }
            let (du, dv) = warp.at(px, py, s, grid);
            let smp = worldgen::render::Sample::warped(grid, s, px, py, du, dv);
            // Rust: a tiny fixed-size list of (polity, weight) pairs; at most four distinct owners.
            let mut tally: [(u32, f32); 4] = [(NONE, 0.0); 4];
            for k in 0..4 {
                let o = t.owner[smp.c[k]];
                // Rust: `iter_mut().find(..)` gives a mutable reference to a matching entry, if there is one.
                match tally.iter_mut().find(|e| e.0 == o && e.1 > 0.0) {
                    Some(e) => e.1 += smp.w[k],
                    None => tally[k] = (o, smp.w[k]),
                }
            }
            row[px] = tally.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(NONE, |e| e.0);
        }
    });
    // 2. Distance (in pixels) to the nearest border, for the band and the line.
    let cap = 6.0f32;
    let mut dist: Vec<f32> = vec![cap; w * h];
    let mut foreign = vec![false; w * h];
    for py in 0..h {
        for px in 0..w {
            let i = py * w + px;
            let o = own[i];
            if water[i] {
                continue;
            }
            // Rust: an array of neighbour indices (wrapping east–west, clamped at the poles).
            let nb = [
                py * w + (px + w - 1) % w,
                py * w + (px + 1) % w,
                if py > 0 { i - w } else { i },
                if py + 1 < h { i + w } else { i },
            ];
            for j in nb {
                if !water[j] && own[j] != o {
                    dist[i] = 0.0;
                    // A border with another polity (not just the edge of the wilds) is drawn darker.
                    foreign[i] |= o != NONE && own[j] != NONE;
                }
            }
        }
    }
    worldgen::render::chamfer(&mut dist, w, h, cap);
    // 3. Colour.
    out.par_chunks_mut(w * 4).enumerate().for_each(|(py, line)| {
        for px in 0..w {
            let i = py * w + px;
            let o = own[i];
            if water[i] || o == NONE {
                // Fully transparent, but parchment-coloured: the zoomed-out copies average neighbouring
                // pixels, and a black "transparent" would muddy the colours at the edges.
                line[px * 4..px * 4 + 4].copy_from_slice(&[237, 225, 195, 0]);
                continue;
            }
            let c = t.colors.get(o as usize).copied().unwrap_or([200, 180, 150]);
            let d = dist[i];
            // Pale wash inside, a stronger band along the border, an ink line on it.
            let band = (1.0 - d / 3.5).clamp(0.0, 1.0);
            let (rgb, a) = if d < 0.75 {
                let ink = if foreign[i] { [96, 72, 52] } else { [150, 128, 100] };
                (ink, if foreign[i] { 0.85 } else { 0.55 })
            } else {
                let k = 0.82 + 0.18 * (1.0 - band);
                ([(c[0] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[2] as f32 * k) as u8], 0.55 + 0.35 * band)
            };
            line[px * 4..px * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], (a * 255.0) as u8]);
        }
    });
    out
}

/// The civilisation map modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CivOverlay {
    /// How much each region's culture knows.
    Technology,
    /// Which culture lives where.
    Cultures,
    /// How many people live where.
    Population,
    /// Where a technique is known.
    Knows(Technique),
}

impl CivOverlay {
    pub fn label(self) -> String {
        match self {
            CivOverlay::Technology => "Technology".into(),
            CivOverlay::Cultures => "Cultures".into(),
            CivOverlay::Population => "Population".into(),
            CivOverlay::Knows(t) => format!("Knows {}", t.name()),
        }
    }
}

/// How advanced a culture is, 0–1: its techniques, weighted by how hard they are.
pub fn tech_level(civ: &Civ, ci: u32) -> f32 {
    let Some(c) = civ.cultures.get(ci as usize) else { return 0.0 };
    let total: f32 = Technique::ALL.iter().map(|t| 1.0 + t.tier() as f32).sum();
    let known: f32 = Technique::ALL.iter().filter(|&&t| c.know.knows(t)).map(|t| 1.0 + t.tier() as f32).sum();
    known / total
}

// Dark blue → teal → yellow → near white.
fn ramp(t: f32) -> [u8; 3] {
    let stops = [[30.0, 40.0, 110.0], [30.0, 140.0, 150.0], [240.0, 210.0, 60.0], [255.0, 250.0, 230.0]];
    let t = t.clamp(0.0, 1.0) * 3.0;
    let k = (t.floor() as usize).min(2);
    let f = t - k as f32;
    // Rust: std::array::from_fn builds the [u8; 3] channel by channel.
    std::array::from_fn(|i| (stops[k][i] + (stops[k + 1][i] - stops[k][i]) * f) as u8)
}

/// Renders a civilisation overlay at `w` × `h` (transparent over water and
/// empty land), plus a legend, in the same way as life's overlays.
pub fn overlay(world: &World, civ: &Civ, kind: CivOverlay, water: &[bool], w: usize, h: usize) -> (Vec<u8>, Option<Legend>) {
    let mut out = vec![0u8; w * h * 4];
    if water.len() != w * h || !civ.is_ready() {
        return (out, None);
    }
    let n = life::env::COUNT;
    // Premultiplied colour and opacity per region, so neighbouring regions blend smoothly.
    let mut field = vec![[0.0f32; 4]; n];
    let max_dens = (0..n).filter(|&r| civ.land.km2[r] > 0.0).map(|r| civ.pop[r] / civ.land.km2[r]).fold(1e-6, f32::max);
    for r in 0..n {
        let c = civ.culture_of[r];
        if c == NONE || civ.pop[r] <= 0.0 {
            continue;
        }
        let (rgb, a) = match kind {
            CivOverlay::Technology => (ramp(tech_level(civ, c)), 0.75),
            CivOverlay::Cultures => (civ.cultures[c as usize].color, 0.7),
            CivOverlay::Population => {
                let d = civ.pop[r] / civ.land.km2[r].max(1.0);
                // Logarithmic: from one person per 100 km² to the densest region.
                let t = ((d / 0.01).max(1.0).ln() / (max_dens / 0.01).max(1.1).ln()).clamp(0.0, 1.0);
                (ramp(t), 0.3 + 0.5 * t)
            }
            CivOverlay::Knows(t) => {
                if civ.cultures[c as usize].know.knows(t) { ([255, 150, 40], 0.75) } else { ([150, 150, 160], 0.35) }
            }
        };
        field[r] = [rgb[0] as f32 * a, rgb[1] as f32 * a, rgb[2] as f32 * a, a];
    }
    let g = world.grid;
    let c = (civ.land_cell() * w) as f32 / g.width as f32;
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let v = (y as f32 + 0.5) / c - 0.5;
        let y0 = v.floor().clamp(0.0, (RH - 1) as f32) as usize;
        let y1 = (y0 + 1).min(RH - 1);
        let fy = (v - v.floor()).clamp(0.0, 1.0);
        for x in 0..w {
            if water[y * w + x] {
                continue;
            }
            let u = (x as f32 + 0.5) / c - 0.5;
            let x0 = u.floor() as isize;
            let fx = u - u.floor();
            let f = |rx: isize, ry: usize| field[ridx(rx, ry)];
            let (a, b, cc, d) = (f(x0, y0), f(x0 + 1, y0), f(x0, y1), f(x0 + 1, y1));
            let mut px = [0.0f32; 4];
            for k in 0..4 {
                px[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (cc[k] * (1.0 - fx) + d[k] * fx) * fy;
            }
            if px[3] < 0.02 {
                continue;
            }
            // Un-premultiply back to a plain colour.
            let al = px[3];
            row[x * 4..x * 4 + 4].copy_from_slice(&[(px[0] / al) as u8, (px[1] / al) as u8, (px[2] / al) as u8, (al * 255.0) as u8]);
        }
    });
    let legend = match kind {
        CivOverlay::Technology => Some(Legend { low: "Few techniques".into(), high: "Many".into(), colors: [ramp(0.0), ramp(1.0)] }),
        CivOverlay::Population => Some(Legend { low: "Sparse".into(), high: "Densest".into(), colors: [ramp(0.0), ramp(1.0)] }),
        CivOverlay::Knows(_) => Some(Legend { low: "Not known".into(), high: "Known".into(), colors: [[150, 150, 160], [255, 150, 40]] }),
        CivOverlay::Cultures => None,
    };
    (out, legend)
}
