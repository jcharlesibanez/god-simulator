//! Rasterises a world into RGBA pixels (one pixel per cell) for each map mode.
//! Engine-independent so the game, tools and tests share it.

// Rust: Biome and World are re-exported at the crate root, so `crate::{...}` can import them directly.
use crate::{Biome, World};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapMode {
    /// "From space": biomes, relief shading, ocean depth.
    Terrain,
    /// Beige land, flat water; polities are drawn on top in later phases.
    Political,
}

// Political map palette: beige land, pale blue water, brown coastline, light blue major rivers.
pub const POLITICAL_LAND: [u8; 3] = [237, 225, 195];
pub const POLITICAL_WATER: [u8; 3] = [168, 200, 224];
const POLITICAL_COAST: [u8; 3] = [140, 124, 96];
const POLITICAL_RIVER: [u8; 3] = [150, 186, 216];

// Base colour (RGB) for each biome in the terrain view.
pub fn biome_color(b: Biome) -> [f32; 3] {
    // Rust: a match used as an expression that picks a value. Every Biome variant must appear or it won't compile.
    let c: [u8; 3] = match b {
        Biome::Ocean => [20, 60, 120],
        Biome::SeaIce => [222, 232, 240],
        Biome::Lake => [46, 96, 150],
        Biome::IceCap => [240, 244, 248],
        Biome::Tundra => [146, 146, 118],
        Biome::Taiga => [52, 82, 56],
        Biome::TemperateGrassland => [148, 158, 92],
        Biome::Shrubland => [146, 136, 88],
        Biome::TemperateForest => [62, 104, 50],
        Biome::TemperateRainforest => [38, 88, 56],
        Biome::Desert => [212, 186, 136],
        Biome::Savanna => [168, 156, 84],
        Biome::TropicalSeasonalForest => [86, 120, 46],
        Biome::TropicalRainforest => [30, 84, 36],
        Biome::Alpine => [128, 118, 108],
    };
    // Rust: arrays also have .map(), used later e.g. `c.map(|v| v * s)`.
    [c[0] as f32, c[1] as f32, c[2] as f32]
}

// Blend two colours: t = 0 gives a, t = 1 gives b.
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Renders the whole map. Returns `width * height * 4` RGBA bytes.
// Rust: `&mut out` below lends the buffer to render_rows to fill in; we get it back once the call returns.
pub fn render(world: &World, mode: MapMode) -> Vec<u8> {
    let mut out = vec![0u8; world.grid.len() * 4];
    render_rows(world, mode, 0, world.grid.height, &mut out);
    out
}

/// Re-renders rows `y0..y1` into a full-map RGBA buffer (for brush updates).
pub fn render_rows(world: &World, mode: MapMode, y0: usize, y1: usize, out: &mut [u8]) {
    let w = world.grid.width;
    // Clamp the end row, then render each row of the range in parallel.
    let y1 = y1.min(world.grid.height);
    // Rust: slice to just the rows we need, then hand each row to a separate thread.
    out[y0 * w * 4..y1 * w * 4]
        .par_chunks_mut(w * 4)
        .enumerate()
        .for_each(|(dy, row)| {
            let y = y0 + dy;
            for x in 0..w {
                let c = match mode {
                    MapMode::Terrain => terrain_px(world, x, y),
                    MapMode::Political => political_px(world, x, y),
                };
                // Write RGBA with full opacity.
                row[x * 4..x * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        });
}

// Brightness multiplier from the terrain slope, so mountains look 3D.
fn hillshade(world: &World, x: usize, y: usize) -> f32 {
    let g = &world.grid;
    // Elevation lookup that wraps x, clamps y, and treats the sea floor as flat.
    // Rust: this closure captures `g` and `world` by shared reference, which is all reading needs.
    let e = |xx: isize, yy: isize| {
        let yy = yy.clamp(0, g.height as isize - 1) as usize;
        world.elevation[g.idx(g.wrap_x(xx), yy)].max(0.0)
    };
    let (xi, yi) = (x as isize, y as isize);
    // Cell width in metres at the equator (Earth's circumference / width).
    let cell_m = 40_075_000.0 / g.width as f32;
    // Cells are narrower near the poles (floored to avoid huge slopes).
    let cos_lat = (g.weight(y) as f32).max(0.2);
    // Rust: `//` comments can also go at the end of a line, as here.
    let k = 18.0; // vertical exaggeration
    // Slope in x and y by central differences.
    let dzdx = (e(xi + 1, yi) - e(xi - 1, yi)) / (2.0 * cell_m * cos_lat) * k;
    let dzdy = (e(xi, yi + 1) - e(xi, yi - 1)) / (2.0 * cell_m) * k;
    // Light from the north-west (y grows southwards).
    let n = [-dzdx, -dzdy, 1.0];
    let l = [-0.6, -0.6, 0.8];
    // Lambert shading: cosine between the surface normal and the light.
    let shade = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2])
        / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    // Normalise so flat ground is ~1.0, and limit how dark or bright it gets.
    (shade / 0.8).clamp(0.45, 1.35)
}

fn terrain_px(world: &World, x: usize, y: usize) -> [u8; 3] {
    let i = world.grid.idx(x, y);
    let e = world.elevation[i];
    // Rust: indexing a Vec<Biome> copies the Biome out, because Biome is Copy.
    let mut b = world.biome[i];
    let water = world.is_water(i);
    // Derived data can lag behind live brush edits.
    if water && !b.is_water() {
        b = Biome::Ocean;
    } else if !water && b.is_water() {
        b = Biome::TemperateGrassland;
    }

    let c = match b {
        // Deeper water is darker (sqrt brings out the shallows).
        Biome::Ocean => {
            let t = (-e / 5500.0).clamp(0.0, 1.0).sqrt();
            lerp3([62, 122, 170].map(|v| v as f32), [8, 28, 70].map(|v| v as f32), t)
        }
        Biome::SeaIce | Biome::Lake => biome_color(b),
        _ => {
            // Rust: `mut` lets us replace c step by step; each lerp3 returns a new array.
            let mut c = biome_color(b);
            // Snow on high peaks.
            if e > 4200.0 || (b == Biome::Alpine && world.temperature[i] < -4.0) {
                c = [236.0, 236.0, 240.0];
            }
            // Slightly paler/browner with altitude.
            // Up to 35% blend toward rocky brown at 4 km.
            let alt = (e / 4000.0).clamp(0.0, 1.0) * 0.35;
            c = lerp3(c, [150.0, 135.0, 115.0], alt);
            // Apply relief shading.
            let s = hillshade(world, x, y);
            c = c.map(|v| v * s);
            // Rivers: paint blue, stronger for bigger rivers (log of flow).
            if world.is_river(i) {
                let strength = (world.flow[i] / world.river_threshold).ln() * 0.35 + 0.55;
                c = lerp3(c, [44.0, 92.0, 150.0], strength.clamp(0.0, 1.0));
            }
            c
        }
    };
    // Shading can push values out of range; clamp to bytes.
    // Rust: casting a float to u8 with `as` truncates, and would saturate out-of-range values anyway; clamp keeps the intent explicit.
    c.map(|v| v.clamp(0.0, 255.0) as u8)
}

fn political_px(world: &World, x: usize, y: usize) -> [u8; 3] {
    let g = &world.grid;
    let i = g.idx(x, y);
    if world.is_water(i) {
        return POLITICAL_WATER;
    }
    // Land touching water is drawn as a coastline.
    let mut coast = false;
    g.for_n4(i, |j| coast |= world.is_water(j));
    if coast {
        POLITICAL_COAST
    // Only major rivers (3× the threshold) show on the political map.
    } else if world.is_river(i) && world.flow[i] > world.river_threshold * 3.0 {
        POLITICAL_RIVER
    } else {
        POLITICAL_LAND
    }
}
