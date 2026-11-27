//! Rasterises life onto the world map as transparent RGBA overlays, drawn on
//! top of either map mode at the same detail as the map itself.

use crate::Biosphere;
use crate::env::{RH, ridx};
use rayon::prelude::*;
use worldgen::World;

/// What the life overlay shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    Off,
    /// Plant biomass: bare ground to lush growth.
    Vegetation,
    /// Number of species living in each region.
    Biodiversity,
    /// Where the selected species lives, and how densely.
    Range,
}

impl Overlay {
    pub const ALL: [Overlay; 4] = [Overlay::Off, Overlay::Vegetation, Overlay::Biodiversity, Overlay::Range];

    pub fn label(self) -> &'static str {
        match self {
            Overlay::Off => "No overlay",
            Overlay::Vegetation => "Vegetation",
            Overlay::Biodiversity => "Biodiversity",
            Overlay::Range => "Species range",
        }
    }

    /// The next overlay in order (for the cycle shortcut).
    pub fn next(self) -> Overlay {
        // Rust: position() finds this overlay's index in ALL; unwrap is safe because every variant is listed.
        let i = Overlay::ALL.iter().position(|&o| o == self).unwrap();
        Overlay::ALL[(i + 1) % Overlay::ALL.len()]
    }
}

/// What the overlay's scale runs from and to, for the legend.
pub struct Legend {
    pub low: String,
    pub high: String,
    /// Colours at the low and high ends.
    pub colors: [[u8; 3]; 2],
}

// A value per region plus how to colour it.
struct Field {
    values: Vec<f32>,
    // Rust: a function pointer type: any plain function (or non-capturing closure) taking f32 and returning ([u8; 3], alpha).
    color: fn(f32) -> ([u8; 3], f32),
}

fn veg_color(t: f32) -> ([u8; 3], f32) {
    // Dusty tan for bare ground to deep green for lush growth.
    (lerp([196, 168, 112], [24, 120, 40], t), 0.72)
}

fn bio_color(t: f32) -> ([u8; 3], f32) {
    // Dark purple → teal → yellow (a perceptual "viridis"-like ramp).
    let c = if t < 0.5 { lerp([68, 1, 84], [33, 145, 140], t * 2.0) } else { lerp([33, 145, 140], [253, 231, 37], t * 2.0 - 1.0) };
    // More opaque where life is richer, so empty land stays readable underneath.
    (c, 0.2 + 0.6 * t.sqrt())
}

fn lerp(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    // Rust: std::array::from_fn builds an array by calling the closure with each index 0, 1, 2.
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}

/// Renders `overlay` for the whole map; `species` picks the species for
/// [`Overlay::Range`]. `water` is a `w` × `h` water mask matching the map
/// raster (see `worldgen::render::Raster`), so the overlay follows its
/// coastline. Returns `w` × `h` RGBA bytes, transparent over water, plus a legend.
pub fn render(
    world: &World,
    life: &Biosphere,
    overlay: Overlay,
    species: Option<u32>,
    water: &[bool],
    w: usize,
    h: usize,
) -> (Vec<u8>, Option<Legend>) {
    let g = world.grid;
    let mut out = vec![0u8; w * h * 4];
    // A mask of the wrong size (not rendered yet) would mean indexing out of bounds; draw nothing instead.
    if water.len() != w * h {
        return (out, None);
    }
    let env = &life.env;
    if !env.is_ready() {
        return (out, None);
    }
    // Range colours come from the species, so it needs its own colour closure (below).
    let mut range_color = [255u8, 255, 255];
    let (field, legend) = match overlay {
        Overlay::Off => return (out, None),
        Overlay::Vegetation => {
            // Relative to the lushest possible region, so deserts look bare and rainforests full.
            let max = env.capacity.iter().cloned().fold(1e-6, f32::max);
            // Rust: `fold(init, f32::max)` passes the f32::max function itself as the folding step.
            let v = life.plants.iter().zip(&env.area).map(|(p, a)| p / a.max(0.05) / max).collect();
            (Field { values: v, color: veg_color }, Legend { low: "Bare".into(), high: "Lush".into(), colors: [veg_color(0.0).0, veg_color(1.0).0] })
        }
        Overlay::Biodiversity => {
            let rich = life.richness();
            let max = rich.iter().cloned().fold(1.0, f32::max);
            let v = rich.iter().map(|r| r / max).collect();
            let legend = Legend { low: "0 species".into(), high: format!("{max:.0} species"), colors: [bio_color(0.0).0, bio_color(1.0).0] };
            (Field { values: v, color: bio_color }, legend)
        }
        Overlay::Range => {
            // Rust: `species.and_then(...)` chains Option-returning steps; filter keeps the species only if it's alive.
            let Some(s) = species.and_then(|id| life.species.get(id as usize)).filter(|s| s.is_alive()) else {
                return (out, None);
            };
            range_color = s.traits.color;
            // Density per unit of land, relative to the species' densest region.
            let dens: Vec<f32> = s.pop.iter().zip(&env.land).map(|(p, l)| if *l > 0.0 { p / l } else { 0.0 }).collect();
            let max = dens.iter().cloned().fold(1e-9, f32::max);
            let v = dens.iter().map(|d| (d / max).sqrt()).collect();
            let legend = Legend { low: "Absent".into(), high: "Densest".into(), colors: [[200, 200, 200], range_color] };
            (Field { values: v, color: veg_color }, legend)
        }
    };
    // Pixels per region side.
    let c = (env.cell * w) as f32 / g.width as f32;
    let range = overlay == Overlay::Range;
    // Each output row is filled on its own thread.
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        // Vertical bilinear weights for this row: which two region rows it lies between.
        let v = (y as f32 + 0.5) / c - 0.5;
        let y0 = v.floor().clamp(0.0, (RH - 1) as f32) as usize;
        let y1 = (y0 + 1).min(RH - 1);
        let fy = (v - v.floor()).clamp(0.0, 1.0);
        for x in 0..w {
            if water[y * w + x] {
                continue;
            }
            // Horizontal weights; columns wrap east–west.
            let u = (x as f32 + 0.5) / c - 0.5;
            let x0 = u.floor() as isize;
            let fx = u - u.floor();
            let f = |rx: isize, ry: usize| field.values[ridx(rx, ry)];
            let t = (f(x0, y0) * (1.0 - fx) + f(x0 + 1, y0) * fx) * (1.0 - fy)
                + (f(x0, y1) * (1.0 - fx) + f(x0 + 1, y1) * fx) * fy;
            let (rgb, a) = if range {
                // Species colour, more opaque where denser; nothing where absent.
                if t < 0.02 {
                    continue;
                }
                (range_color, 0.25 + 0.65 * t)
            } else {
                // Rust: parentheses around `field.color` call the function stored in the field (without them, Rust would look for a method named color).
                (field.color)(t)
            };
            row[x * 4..x * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], (a * 255.0) as u8]);
        }
    });
    (out, Some(legend))
}
