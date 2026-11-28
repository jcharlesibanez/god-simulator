//! Rasterises a world into RGBA pixels for each map mode.
//!
//! The map is drawn at several pixels per grid cell (see [`detail_scale`]):
//! values are blended smoothly between neighbouring cells and roughened with
//! fine fractal noise, so coastlines and relief look natural when zoomed in
//! instead of blocky. Rivers aren't rasterised; the game draws them as vector
//! lines (see [`crate::rivers`]). Engine-independent so the game, tools and
//! tests share it.

// Rust: Biome and World are re-exported at the crate root, so `crate::{...}` can import them directly.
use crate::noise::Fbm;
use crate::{Biome, Grid, World};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapMode {
    /// "From space": biomes, relief shading, ocean depth.
    Terrain,
    /// Beige land, flat water, atlas styling; polities are drawn on top in later phases.
    Political,
}

// Political map palette: beige land, pale blue water, brown coastline, light blue rivers.
pub const POLITICAL_LAND: [u8; 3] = [237, 225, 195];
pub const POLITICAL_WATER: [u8; 3] = [168, 200, 224];
pub const POLITICAL_COAST: [u8; 3] = [124, 106, 78];
pub const POLITICAL_RIVER: [u8; 3] = [92, 142, 200];
// Water-lining ripples along political coasts, slightly darker than the water.
const POLITICAL_RIPPLE: [f32; 3] = [128.0, 166.0, 200.0];
// Ocean colours for the terrain view: shelf, abyss, and the turquoise of sunlit shallows.
// Rust: written as float literals because constants must be computable at compile time, and array .map() isn't allowed there.
const OCEAN_SHALLOW: [f32; 3] = [52.0, 112.0, 162.0];
const OCEAN_DEEP: [f32; 3] = [8.0, 24.0, 62.0];
const OCEAN_GLOW: [f32; 3] = [58.0, 158.0, 172.0];
const LAKE: [f32; 3] = [46.0, 100.0, 152.0];
const SEA_ICE: [f32; 3] = [222.0, 232.0, 240.0];
/// Terrain-view river colour, for the game's vector rivers.
pub const TERRAIN_RIVER: [u8; 3] = [62, 122, 186];

/// Pixels per cell side: 4 on Small and Medium worlds, 2 on Large (so the
/// texture never exceeds 4096 pixels across).
pub fn detail_scale(grid: &Grid) -> usize {
    if grid.width >= 2048 { 2 } else { 4 }
}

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

/// A rendered map: RGBA bytes plus which pixels are water (other overlays
/// use the mask so they line up with the smooth coastline).
pub struct Raster {
    pub scale: usize,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub water: Vec<bool>,
}

/// Renders the whole map.
pub fn render(world: &World, mode: MapMode) -> Raster {
    let s = detail_scale(&world.grid);
    let (w, h) = (world.grid.width * s, world.grid.height * s);
    let mut r = Raster { scale: s, width: w, height: h, rgba: vec![0u8; w * h * 4], water: vec![false; w * h] };
    render_rows(world, mode, 0, h, &mut r.rgba, &mut r.water);
    r
}

/// Re-renders pixel rows `py0..py1` into full-map buffers (for brush updates).
// Rust: `&mut [u8]` lends the caller's buffer; we fill part of it and the caller keeps ownership.
pub fn render_rows(world: &World, mode: MapMode, py0: usize, py1: usize, rgba: &mut [u8], water: &mut [bool]) {
    let g = world.grid;
    let s = detail_scale(&g);
    let (w, h) = (g.width * s, g.height * s);
    let py1 = py1.min(h);
    if py0 >= py1 {
        return;
    }
    // Work on a band with a margin, because coast distances need to see land and water beyond the rows we output.
    let margin = 7 * s;
    let b0 = py0.saturating_sub(margin);
    let b1 = (py1 + margin).min(h);
    let bh = b1 - b0;
    let fields = CellFields::new(world, b0 / s, b1.div_ceil(s));
    let noise = DetailNoise::new(world);

    // Pass 1: which pixels are water, plus the per-pixel noise reused below.
    // Each pixel looks up the cell grid at a position nudged by smooth noise ("domain warping"),
    // which turns the grid's straight edges and corners into natural, wandering shapes.
    let mut is_water = vec![false; w * bh];
    let mut n_detail = vec![0.0f32; w * bh];
    let mut warp = vec![(0.0f32, 0.0f32); w * bh];
    // The noise is smooth at the scale of a couple of pixels, so it's evaluated on every
    // other pixel and interpolated in between: four times less work for the same look.
    let (nw, nh) = (w / 2, bh / 2 + 2);
    let ngrid: Vec<(f32, f32, f32)> = (0..nw * nh)
        .into_par_iter()
        .map(|k| noise.at(2 * (k % nw), (b0 + 2 * (k / nw)).min(h - 1), s, &g))
        .collect();
    // Rust: a closure that bilinearly interpolates the coarse noise grid at a pixel; it borrows `ngrid`.
    let noise_at = |px: usize, py: usize| {
        let (gx0, fx) = (px / 2, (px % 2) as f32 * 0.5);
        let gx1 = (gx0 + 1) % nw;
        let (gy0, fy) = ((py - b0) / 2, ((py - b0) % 2) as f32 * 0.5);
        let gy1 = (gy0 + 1).min(nh - 1);
        let (a, b, c, d) = (ngrid[gy0 * nw + gx0], ngrid[gy0 * nw + gx1], ngrid[gy1 * nw + gx0], ngrid[gy1 * nw + gx1]);
        let mix = |p: f32, q: f32, r: f32, t: f32| (p * (1.0 - fx) + q * fx) * (1.0 - fy) + (r * (1.0 - fx) + t * fx) * fy;
        (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1), mix(a.2, b.2, c.2, d.2))
    };
    // Rust: zip three parallel iterators over matching rows; each thread fills one row of each buffer.
    is_water
        .par_chunks_mut(w)
        .zip(n_detail.par_chunks_mut(w))
        .zip(warp.par_chunks_mut(w))
        .enumerate()
        .for_each(|(row, ((wat, nd), wp))| {
            let py = b0 + row;
            for px in 0..w {
                let n = noise_at(px, py);
                let (du, dv) = (n.0 * WARP, n.1 * WARP);
                let smp = Sample::warped(&g, s, px, py, du, dv);
                // Smooth land score: positive over land, negative over water, roughened by fine noise.
                let score: f32 = (0..4).map(|k| smp.w[k] * fields.land(smp.c[k])).sum::<f32>() + 0.22 * n.2;
                wat[px] = score <= 0.0;
                nd[px] = n.2;
                wp[px] = (du, dv);
            }
        });

    // Pass 2: distance (in pixels) from each water pixel to land and from each land pixel to water.
    let cap = margin as f32;
    let mut to_land: Vec<f32> = is_water.iter().map(|&wt| if wt { cap } else { 0.0 }).collect();
    let mut to_water: Vec<f32> = is_water.iter().map(|&wt| if wt { 0.0 } else { cap }).collect();
    // Rust: rayon::join runs both closures in parallel and waits for both.
    rayon::join(|| chamfer(&mut to_land, w, bh, cap), || chamfer(&mut to_water, w, bh, cap));

    // Pass 3: colour the requested rows.
    let out = &mut rgba[py0 * w * 4..py1 * w * 4];
    out.par_chunks_mut(w * 4).enumerate().for_each(|(row, line)| {
        let py = py0 + row;
        let bi = (py - b0) * w;
        for px in 0..w {
            let i = bi + px;
            let smp = Sample::warped(&g, s, px, py, warp[i].0, warp[i].1);
            let c = match mode {
                MapMode::Terrain => terrain_px(&fields, &smp, is_water[i], n_detail[i], to_land[i] / s as f32),
                MapMode::Political => political_px(is_water[i], n_detail[i], to_land[i], to_water[i], s as f32),
            };
            // Rust: `as u8` after clamping converts each channel to a byte.
            line[px * 4..px * 4 + 4].copy_from_slice(&[
                c[0].clamp(0.0, 255.0) as u8,
                c[1].clamp(0.0, 255.0) as u8,
                c[2].clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    });
    // Rust: copy_from_slice copies a whole slice at once (lengths must match).
    water[py0 * w..py1 * w].copy_from_slice(&is_water[(py0 - b0) * w..(py1 - b0) * w]);
}

/// Bilinear sampling footprint of one pixel: the four surrounding cells and their weights.
pub struct Sample {
    pub c: [usize; 4],
    pub w: [f32; 4],
}

/// How far (in cells) pixels' grid lookups are nudged by noise.
const WARP: f32 = 0.7;

impl Sample {
    /// Pixel (`px`, `py`) at `s` pixels per cell. Columns wrap; rows clamp at the poles.
    #[inline]
    pub fn at(g: &Grid, s: usize, px: usize, py: usize) -> Sample {
        Sample::warped(g, s, px, py, 0.0, 0.0)
    }

    /// Like [`Sample::at`], looking up the grid `du`, `dv` cells away from the pixel's true position.
    #[inline]
    pub fn warped(g: &Grid, s: usize, px: usize, py: usize, du: f32, dv: f32) -> Sample {
        // Position in cell units, relative to cell centres.
        let u = (px as f32 + 0.5) / s as f32 - 0.5 + du;
        let v = (py as f32 + 0.5) / s as f32 - 0.5 + dv;
        let x0 = u.floor() as isize;
        let fx = u - u.floor();
        let y0f = v.floor();
        let fy = if v < 0.0 { 0.0 } else { v - y0f };
        let y0 = (y0f.max(0.0) as usize).min(g.height - 1);
        let y1 = (y0 + 1).min(g.height - 1);
        let (xa, xb) = (g.wrap_x(x0), g.wrap_x(x0 + 1));
        Sample {
            c: [g.idx(xa, y0), g.idx(xb, y0), g.idx(xa, y1), g.idx(xb, y1)],
            w: [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy],
        }
    }
}

/// The same wiggle the map's coastlines get, for overlays drawn from the cell
/// grid (such as political borders) that should follow it.
pub struct Warp(DetailNoise);

impl Warp {
    pub fn new(world: &World) -> Warp {
        Warp(DetailNoise::new(world))
    }

    /// How far (in cells) the map looks up pixel (`px`, `py`) of a raster
    /// with `s` pixels per cell, as (du, dv).
    pub fn at(&self, px: usize, py: usize, s: usize, g: &Grid) -> (f32, f32) {
        let n = self.0.at(px, py, s, g);
        (n.0 * WARP, n.1 * WARP)
    }
}

/// Fine fractal noise sampled on the sphere (so it wraps seamlessly): two
/// fields for the domain warp, and one that textures the surface.
struct DetailNoise {
    warp_u: Fbm,
    warp_v: Fbm,
    texture: Fbm,
}

impl DetailNoise {
    fn new(world: &World) -> Self {
        // Feature size of about two cells, whatever the map size.
        let f = world.grid.width as f64 / 12.0;
        let seed = world.params.seed;
        DetailNoise {
            warp_u: Fbm::new(seed ^ 0xC0A5, 3, f * 0.7),
            warp_v: Fbm::new(seed ^ 0xC0A6, 3, f * 0.7),
            texture: Fbm::new(seed ^ 0x7E47, 3, f * 2.0),
        }
    }

    // (warp u, warp v, texture) noise at a pixel, each roughly in [-1, 1].
    // Rust: returning a tuple of three f32s; callers read them as .0, .1 and .2.
    #[inline]
    fn at(&self, px: usize, py: usize, s: usize, g: &Grid) -> (f32, f32, f32) {
        let lon = (px as f64 + 0.5) / (g.width * s) as f64 * std::f64::consts::TAU;
        let lat = std::f64::consts::FRAC_PI_2 - (py as f64 + 0.5) / (g.height * s) as f64 * std::f64::consts::PI;
        let p = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
        (self.warp_u.get(p) as f32, self.warp_v.get(p) as f32, self.texture.get(p) as f32)
    }
}

/// Per-cell values the pixel shader blends, for a band of cell rows.
struct CellFields<'a> {
    world: &'a World,
    // First cell row held, and the band's per-cell arrays (indexed by cell - row0 * width).
    row0: usize,
    land_rgb: Vec<[f32; 3]>,
    shade: Vec<f32>,
    // Softened land/water field: positive on land, negative on water (see `soft_land`).
    land_s: Vec<f32>,
}

// Rust: `impl<'a>` because CellFields borrows the world for lifetime 'a; the struct can't outlive the world it points to.
impl<'a> CellFields<'a> {
    fn new(world: &'a World, cy0: usize, cy1: usize) -> Self {
        let g = world.grid;
        // Two extra rows each way, because warped lookups can reach a little beyond the band.
        let cy0 = cy0.saturating_sub(2);
        let cy1 = (cy1 + 2).min(g.height);
        let n = (cy1 - cy0) * g.width;
        // Rust: (0..n).into_par_iter() is a parallel range; map + collect builds the Vec on many threads, in order.
        let land_rgb = (0..n)
            .into_par_iter()
            .map(|k| {
                let i = cy0 * g.width + k;
                land_color(world, i)
            })
            .collect();
        let shade = (0..n)
            .into_par_iter()
            .map(|k| {
                let (x, y) = g.xy(cy0 * g.width + k);
                hillshade(world, x, y)
            })
            .collect();
        let land_s = (0..n).into_par_iter().map(|k| soft_land(world, cy0 * g.width + k)).collect();
        CellFields { world, row0: cy0, land_rgb, shade, land_s }
    }

    #[inline]
    fn local(&self, i: usize) -> usize {
        i - self.row0 * self.world.grid.width
    }

    #[inline]
    fn land(&self, i: usize) -> f32 {
        self.land_s[self.local(i)]
    }
}

// The land/water field around cell `i`, blurred over its neighbours so the
// coastline drawn through it rounds the grid's corners. A cell never flips
// sign, so even one-cell islands and lakes survive as small blobs.
fn soft_land(world: &World, i: usize) -> f32 {
    let sign = |j: usize| if world.is_water(j) { -1.0f32 } else { 1.0 };
    let me = sign(i);
    let mut sum = 2.0 * me;
    let mut wsum = 2.0;
    world.grid.for_n8(i, |j| {
        sum += sign(j);
        wsum += 1.0;
    });
    let v = sum / wsum;
    // Rust: f32::copysign gives the magnitude of the first number with the sign of the second.
    if v * me < 0.15 { 0.15f32.copysign(me) } else { v }
}

// A land cell's colour before shading: biome, snow on peaks, browner with altitude.
fn land_color(world: &World, i: usize) -> [f32; 3] {
    let e = world.elevation[i];
    let mut b = world.biome[i];
    // Derived data can lag behind live brush edits.
    if b.is_water() {
        b = Biome::TemperateGrassland;
    }
    let mut c = biome_color(b);
    // Snow on high peaks.
    if e > 4200.0 || (b == Biome::Alpine && world.temperature[i] < -4.0) {
        c = [236.0, 236.0, 240.0];
    }
    // Up to 35% blend toward rocky brown at 4 km.
    let alt = (e / 4000.0).clamp(0.0, 1.0) * 0.35;
    lerp3(c, [150.0, 135.0, 115.0], alt)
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
    let k = 18.0; // vertical exaggeration
    // Slope in x and y by central differences.
    let dzdx = (e(xi + 1, yi) - e(xi - 1, yi)) / (2.0 * cell_m * cos_lat) * k;
    let dzdy = (e(xi, yi + 1) - e(xi, yi - 1)) / (2.0 * cell_m) * k;
    // Light from the north-west (y grows southwards).
    let n = [-dzdx, -dzdy, 1.0];
    let l = [-0.6, -0.6, 0.8];
    // Lambert shading: cosine between the surface normal and the light.
    let shade = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]) / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    // Normalise so flat ground is ~1.0, and limit how dark or bright it gets.
    (shade / 0.8).clamp(0.45, 1.35)
}

// Weighted average over just the sample's cells that pass `keep` (falling back to all four).
// Rust: `impl Fn(usize) -> bool` and `impl Fn(usize) -> T`: two closures passed in; generic T lets this average floats or colours.
#[inline]
fn blend<T: Copy + Default + std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>>(
    smp: &Sample,
    keep: impl Fn(usize) -> bool,
    val: impl Fn(usize) -> T,
) -> T {
    let mut sum = T::default();
    let mut wsum = 0.0;
    for k in 0..4 {
        if keep(smp.c[k]) {
            sum = sum + val(smp.c[k]) * smp.w[k];
            wsum += smp.w[k];
        }
    }
    if wsum <= 1e-6 {
        // No cell of the wanted kind nearby (a noise-made sliver): use the nearest cell's value.
        let k = (0..4).max_by(|&a, &b| smp.w[a].total_cmp(&smp.w[b])).unwrap();
        return val(smp.c[k]);
    }
    sum * (1.0 / wsum)
}

// A colour wrapper so `blend` can average RGB triples (arrays don't implement Add/Mul themselves).
// Rust: a tuple struct around [f32; 3]; implementing the Add and Mul traits gives it + and * operators.
#[derive(Clone, Copy, Default)]
struct Rgb([f32; 3]);
impl std::ops::Add for Rgb {
    type Output = Rgb;
    fn add(self, o: Rgb) -> Rgb {
        Rgb([self.0[0] + o.0[0], self.0[1] + o.0[1], self.0[2] + o.0[2]])
    }
}
impl std::ops::Mul<f32> for Rgb {
    type Output = Rgb;
    fn mul(self, k: f32) -> Rgb {
        Rgb(self.0.map(|v| v * k))
    }
}

/// `dl` = distance to land in cells (for water pixels).
fn terrain_px(f: &CellFields, smp: &Sample, water: bool, tex: f32, dl: f32) -> [f32; 3] {
    let world = f.world;
    if !water {
        // Land: blend neighbouring land colours and shading, then add fine texture and relief.
        let base = blend(smp, |i| !world.is_water(i), |i| Rgb(f.land_rgb[f.local(i)])).0;
        let shade = blend(smp, |_| true, |i| f.shade[f.local(i)]);
        let elev = blend(smp, |i| !world.is_water(i), |i| world.elevation[i].max(0.0));
        // Rugged ground gets stronger relief texture than plains.
        let rugged = (elev / 2500.0).clamp(0.0, 1.0);
        let detail = 1.0 + tex * (0.05 + 0.13 * rugged);
        return base.map(|v| v * shade * detail);
    }
    // Water: lakes are flat blue; seas shade with depth.
    let lake = blend(smp, |i| world.is_water(i), |i| if world.lake[i] { 1.0 } else { 0.0 });
    if lake > 0.5 {
        return LAKE.map(|v| v * (1.0 + tex * 0.03));
    }
    let depth = blend(smp, |i| world.is_water(i) && !world.lake[i], |i| (-world.elevation[i]).max(0.0));
    // Deeper water is darker (sqrt brings out the shelf).
    let t = (depth / 5500.0).clamp(0.0, 1.0).sqrt();
    let mut c = lerp3(OCEAN_SHALLOW, OCEAN_DEEP, t);
    // Sunlit shallows glow turquoise near the coast, fading with distance and depth.
    let glow = (-dl / 1.3).exp() * (1.0 - depth / 2500.0).clamp(0.0, 1.0);
    c = lerp3(c, OCEAN_GLOW, 0.65 * glow);
    // A faint pale line of surf right at the shore.
    c = lerp3(c, [150.0, 200.0, 210.0], 0.35 * (-dl / 0.18).exp());
    // Gentle sheen so open ocean isn't flat.
    c = c.map(|v| v * (1.0 + tex * 0.035));
    // Sea ice on top.
    let ice = blend(smp, |i| world.is_water(i), |i| if world.biome[i] == Biome::SeaIce { 1.0 } else { 0.0 });
    lerp3(c, SEA_ICE.map(|v| v * (1.0 + tex * 0.02)), ice.clamp(0.0, 1.0))
}

/// Atlas styling: parchment-grained beige land with an ink coastline, and water
/// with "water-lining" (ripples parallel to the coast). Distances are in pixels.
fn political_px(water: bool, tex: f32, to_land: f32, to_water: f32, s: f32) -> [f32; 3] {
    let land = POLITICAL_LAND.map(|v| v as f32);
    if !water {
        // Parchment grain: tiny brightness variations, warmer in the darker spots.
        let mut c = land.map(|v| v * (1.0 + 0.022 * tex));
        c[2] *= 1.0 - 0.012 * tex.max(0.0);
        // Ink coastline about 1.4 pixels wide on the land side, anti-aliased.
        let ink = (1.6 - to_water).clamp(0.0, 1.0);
        return lerp3(c, POLITICAL_COAST.map(|v| v as f32), ink);
    }
    let mut c = POLITICAL_WATER.map(|v| v as f32 * (1.0 + 0.01 * tex));
    // Four ripple lines, each fainter than the last.
    let spacing = 1.6 * s;
    for k in 1..=4 {
        let d = (to_land - k as f32 * spacing).abs();
        let a = (1.0 - d / 0.9).clamp(0.0, 1.0) * (1.0 - (k - 1) as f32 / 4.0) * 0.6;
        c = lerp3(c, POLITICAL_RIPPLE, a);
    }
    c
}

/// Approximate Euclidean distance transform (chamfer 1/√2), wrapping east–west.
/// `d` holds 0 at sources and `cap` elsewhere on entry; distances on exit (≤ cap).
pub fn chamfer(d: &mut [f32], w: usize, h: usize, cap: f32) {
    const D1: f32 = 1.0;
    const D2: f32 = std::f32::consts::SQRT_2;
    // After a full row, sweep on past the seam for a while so distances flow across the wrap.
    let extra = (cap as usize + 2).min(w);
    // Forward pass: from the top-left, using neighbours already visited (left and the row above).
    for y in 0..h {
        for k in 0..w + extra {
            let x = k % w;
            let (xl, xr) = ((x + w - 1) % w, (x + 1) % w);
            let mut v = d[y * w + x].min(d[y * w + xl] + D1);
            if y > 0 {
                let r = (y - 1) * w;
                v = v.min(d[r + xl] + D2).min(d[r + x] + D1).min(d[r + xr] + D2);
            }
            d[y * w + x] = v;
        }
    }
    // Backward pass: from the bottom-right, using right and the row below.
    for y in (0..h).rev() {
        for k in 0..w + extra {
            let x = w - 1 - (k % w);
            let (xl, xr) = ((x + w - 1) % w, (x + 1) % w);
            let mut v = d[y * w + x].min(d[y * w + xr] + D1);
            if y + 1 < h {
                let r = (y + 1) * w;
                v = v.min(d[r + xl] + D2).min(d[r + x] + D1).min(d[r + xr] + D2);
            }
            d[y * w + x] = v.min(cap);
        }
    }
}

/// Halves an RGBA image (2×2 box filter), for the zoomed-out levels of detail.
pub fn downsample(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (w2, h2) = (w / 2, h / 2);
    let mut out = vec![0u8; w2 * h2 * 4];
    out.par_chunks_mut(w2 * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w2 {
            for ch in 0..4 {
                // Rust: a closure reading one channel of one source pixel; `as u32` widens so the sum can't overflow.
                let px = |xx: usize, yy: usize| src[(yy * w + xx) * 4 + ch] as u32;
                let sum = px(2 * x, 2 * y) + px(2 * x + 1, 2 * y) + px(2 * x, 2 * y + 1) + px(2 * x + 1, 2 * y + 1);
                row[x * 4 + ch] = ((sum + 2) / 4) as u8;
            }
        }
    });
    out
}

/// Which map pixels belong to `feature` (at full detail), following the
/// smooth coastline. `water` is the raster's water mask.
pub fn feature_mask(world: &World, feature: u32, water: &[bool]) -> Vec<bool> {
    let g = world.grid;
    let s = detail_scale(&g);
    let (w, h) = (g.width * s, g.height * s);
    let mut inside = vec![false; w * h];
    // Each pixel belongs to the strongest-weighted neighbouring cell of the same kind (land or water).
    inside.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
        for px in 0..w {
            let smp = Sample::at(&g, s, px, py);
            let wt = water[py * w + px];
            let mut best = (f32::MIN, u32::MAX);
            for k in 0..4 {
                let c = smp.c[k];
                if world.is_water(c) == wt && smp.w[k] > best.0 {
                    best = (smp.w[k], world.feature_of[c]);
                }
            }
            if best.1 == u32::MAX {
                // No same-kind cell around this sliver: take the nearest cell's feature.
                let k = (0..4).max_by(|&a, &b| smp.w[a].total_cmp(&smp.w[b])).unwrap();
                best.1 = world.feature_of[smp.c[k]];
            }
            row[px] = best.1 == feature;
        }
    });
    inside
}

/// Halves a mask: a pixel is set if at least two of its 2×2 block are.
pub fn downsample_mask(src: &[bool], w: usize, h: usize) -> Vec<bool> {
    let (w2, h2) = (w / 2, h / 2);
    (0..w2 * h2)
        .map(|k| {
            let (x, y) = (k % w2, k / w2);
            // Rust: `as u8` turns each bool into 0 or 1 so they can be counted.
            let n = src[2 * y * w + 2 * x] as u8
                + src[2 * y * w + 2 * x + 1] as u8
                + src[(2 * y + 1) * w + 2 * x] as u8
                + src[(2 * y + 1) * w + 2 * x + 1] as u8;
            n >= 2
        })
        .collect()
}

/// A selection highlight from a mask: a soft gold fill with a bright outline
/// `radius` pixels thick (pass a bigger radius for the zoomed-out copies).
pub fn highlight(inside: &[bool], w: usize, h: usize, radius: i32) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    out.par_chunks_mut(w * 4).enumerate().for_each(|(py, row)| {
        for px in 0..w {
            if !inside[py * w + px] {
                continue;
            }
            // An edge pixel has a pixel outside the feature within `radius` (a square neighbourhood).
            let mut edge = false;
            for dy in -radius..=radius {
                let y = py as i32 + dy;
                if y < 0 || y >= h as i32 {
                    continue;
                }
                for dx in -radius..=radius {
                    let x = (px as i32 + dx).rem_euclid(w as i32) as usize;
                    edge |= !inside[y as usize * w + x];
                }
            }
            let c = if edge { [255, 214, 64, 255] } else { [255, 226, 110, 60] };
            row[px * 4..px * 4 + 4].copy_from_slice(&c);
        }
    });
    out
}
