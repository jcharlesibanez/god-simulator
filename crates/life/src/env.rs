//! The coarse region grid life lives on, and each region's environment
//! summarised from the world's cells.
//!
//! A Medium world has half a million cells, too many to track hundreds of
//! species in each. Life instead runs on a fixed 128 × 64 grid of regions
//! (each region covers 4×4, 8×8 or 16×16 cells depending on world size), so
//! the simulation costs the same on every map size.

// Rust: `use` brings names from other crates into scope. worldgen is our own world-generation crate, listed as a dependency in Cargo.toml.
use worldgen::{Biome, NO_FEATURE, World};

/// Regions across (east–west) and down (north–south).
// Rust: `pub const` is a compile-time constant visible to other modules; constants always need an explicit type.
pub const RW: usize = 128;
pub const RH: usize = 64;
/// Total number of regions.
pub const COUNT: usize = RW * RH;

// Bits in `Env::links`: which neighbouring regions a walking animal can reach.
// Rust: u8 is an unsigned 8-bit integer; `1 << 2` shifts the bit left, giving 4. Each direction gets its own bit so all four fit in one byte.
pub const LINK_W: u8 = 1 << 0;
pub const LINK_E: u8 = 1 << 1;
pub const LINK_N: u8 = 1 << 2;
pub const LINK_S: u8 = 1 << 3;

/// Region index from region coordinates; `rx` wraps east–west.
// Rust: #[inline] hints that this tiny function should be pasted into its callers. `isize` is a signed integer, so callers can pass -1 for "one to the west".
#[inline]
pub fn ridx(rx: isize, ry: usize) -> usize {
    // Rust: rem_euclid is a modulo that never goes negative (-1 → RW-1), which is exactly the east–west wrap.
    ry * RW + rx.rem_euclid(RW as isize) as usize
}

/// Region coordinates from a region index.
// Rust: returning a tuple `(usize, usize)` hands back two values at once.
#[inline]
pub fn rxy(r: usize) -> (usize, usize) {
    (r % RW, r / RW)
}

/// Shortest east–west distance in regions between two columns (wrapping).
#[inline]
pub fn rdx(a: usize, b: usize) -> usize {
    // Rust: abs_diff gives |a - b| for unsigned integers without risking a negative (which unsigned types can't hold).
    let d = a.abs_diff(b);
    d.min(RW - d)
}

/// Per-region environment. Rebuilt from the world whenever its terrain or
/// climate changes; never saved (it can always be recomputed).
// Rust: derive(Clone, Default) auto-writes .clone() and Env::default() (all Vecs empty, numbers 0).
#[derive(Clone, Default)]
pub struct Env {
    /// Cells per region side (4, 8 or 16).
    pub cell: usize,
    /// Fraction of the region's cells that are land.
    pub land: Vec<f32>,
    /// Surface area relative to an equatorial region (shrinks toward the poles).
    pub area: Vec<f32>,
    /// Mean temperature (°C) and moisture (0–1) over the region's land cells.
    pub temp: Vec<f32>,
    pub moist: Vec<f32>,
    /// Tree cover over the land, 0 (open country) to 1 (closed forest).
    pub cover: Vec<f32>,
    /// Most plant biomass the region can hold (0 for ice, rock or open water).
    pub capacity: Vec<f32>,
    /// `LINK_*` bits: walkers can cross into that neighbour over land.
    pub links: Vec<u8>,
    /// The world feature (continent or island) owning most of the region's land.
    pub landmass: Vec<u32>,
    /// Density above which a species counts as present here, and below which
    /// it dies out locally. Both scale with the land area, so small islands
    /// can still hold (small) populations.
    pub present: Vec<f32>,
    pub vanish: Vec<f32>,
    /// The region's land cells (world cell indices), used to place herds on the map.
    // Rust: Vec<Vec<u32>> is a list of lists: one inner Vec per region, each of its own length.
    pub land_cells: Vec<Vec<u32>>,
}

/// Plant productivity of one cell, 0–1, after the "Miami model" of net
/// primary production: growth is set by whichever of warmth or water is
/// scarcer. Rainforests come out near 0.9, steppe around 0.4, tundra and
/// deserts around 0.1 (sparse, but enough for hardy animals).
pub fn productivity(t: f32, m: f32, biome: Biome) -> f32 {
    // Warmth: a logistic curve, ~0.2 at 0 °C and ~0.9 at 30 °C.
    // Rust: f32 methods like exp() are called on the value itself: (x).exp() is e^x.
    let ft = 1.0 / (1.0 + (1.315 - 0.119 * t).exp());
    // Water: rises steeply out of desert, then levels off.
    let fm = 1.0 - (-2.2 * m).exp();
    // Rust: a `match` expression produces a value; `_` is the catch-all arm.
    let mult = match biome {
        Biome::IceCap | Biome::Ocean | Biome::SeaIce | Biome::Lake => 0.0,
        Biome::Alpine => 0.4,
        _ => 1.0,
    };
    // Rust: f32::min returns the smaller of the two numbers.
    ft.min(fm) * mult
}

/// Tree cover of a biome, 0–1.
pub fn tree_cover(b: Biome) -> f32 {
    match b {
        Biome::TemperateRainforest | Biome::TropicalRainforest => 1.0,
        Biome::TemperateForest => 0.9,
        Biome::Taiga | Biome::TropicalSeasonalForest => 0.8,
        Biome::Shrubland => 0.35,
        Biome::Savanna => 0.3,
        Biome::TemperateGrassland | Biome::Alpine => 0.1,
        Biome::Tundra => 0.05,
        Biome::Desert => 0.02,
        // Rust: `|` in a pattern matches any of the listed variants.
        Biome::IceCap | Biome::Ocean | Biome::SeaIce | Biome::Lake => 0.0,
    }
}

impl Env {
    /// Summarises the world's cells into regions.
    pub fn from_world(world: &World) -> Env {
        // Rust: Grid is a small Copy type, so `let g = world.grid` copies it out rather than borrowing.
        let g = world.grid;
        // World widths are 512, 1024 or 2048, all divisible by RW, so regions tile the map exactly.
        let c = g.width / RW;
        // Rust: vec![value; n] makes a Vec of n copies of value.
        let mut env = Env {
            cell: c,
            land: vec![0.0; COUNT],
            area: vec![0.0; COUNT],
            temp: vec![0.0; COUNT],
            moist: vec![0.0; COUNT],
            cover: vec![0.0; COUNT],
            capacity: vec![0.0; COUNT],
            links: vec![0; COUNT],
            landmass: vec![NO_FEATURE; COUNT],
            present: vec![f32::INFINITY; COUNT],
            vanish: vec![f32::INFINITY; COUNT],
            // Rust: vec![Vec::new(); n] clones the empty Vec n times (it requires Clone, which Vec has).
            land_cells: vec![Vec::new(); COUNT],
        };
        let is_land = |i: usize| !world.is_water(i);
        // Rust: `for r in 0..COUNT` loops r from 0 up to COUNT-1 (the end of a range is excluded).
        for r in 0..COUNT {
            let (rx, ry) = rxy(r);
            // Cell area relative to the equator, taken at the region's middle row.
            env.area[r] = g.weight(ry * c + c / 2) as f32;
            // Count land cells and tally the feature that owns each, to find the dominant landmass.
            // Rust: a small Vec of (feature, count) pairs; a region rarely touches more than two or three landmasses, so a linear search is fine.
            let mut owners: Vec<(u32, u32)> = Vec::new();
            let (mut t, mut m, mut cov, mut cap) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut n = 0u32;
            for y in ry * c..(ry + 1) * c {
                for x in rx * c..(rx + 1) * c {
                    let i = g.idx(x, y);
                    if !is_land(i) {
                        continue;
                    }
                    n += 1;
                    t += world.temperature[i];
                    m += world.moisture[i];
                    cov += tree_cover(world.biome[i]);
                    cap += productivity(world.temperature[i], world.moisture[i], world.biome[i]);
                    env.land_cells[r].push(i as u32);
                    let f = world.feature_of[i];
                    // Rust: iter_mut().find() returns Option<&mut (u32, u32)>, a mutable reference into the Vec we can bump in place.
                    match owners.iter_mut().find(|(id, _)| *id == f) {
                        Some((_, k)) => *k += 1,
                        None => owners.push((f, 1)),
                    }
                }
            }
            if n == 0 {
                continue;
            }
            let nf = n as f32;
            env.land[r] = nf / (c * c) as f32;
            env.present[r] = crate::dynamics::PRESENT * env.land[r];
            env.vanish[r] = crate::dynamics::EPS * env.land[r];
            env.temp[r] = t / nf;
            env.moist[r] = m / nf;
            env.cover[r] = cov / nf;
            // Capacity scales with how much of the region is land and with its true area.
            env.capacity[r] = cap / (c * c) as f32 * env.area[r];
            // Rust: max_by_key picks the pair with the biggest count; `.map(|(id, _)| id)` keeps just the feature id.
            env.landmass[r] = owners.iter().max_by_key(|(_, k)| *k).map(|(id, _)| *id).unwrap_or(NO_FEATURE);
        }
        // Walker links: two neighbouring regions connect if land cells touch across their shared edge.
        for r in 0..COUNT {
            let (rx, ry) = rxy(r);
            // East edge: the region's last column against the next region's first column (wrapping).
            let xe = rx * c + c - 1;
            // Rust: (lo..hi).any(closure) is true if the closure returns true for at least one value.
            let east = (ry * c..(ry + 1) * c).any(|y| {
                is_land(g.idx(xe, y)) && is_land(g.idx(g.wrap_x(xe as isize + 1), y))
            });
            if east {
                env.links[r] |= LINK_E;
                env.links[ridx(rx as isize + 1, ry)] |= LINK_W;
            }
            // South edge: the region's bottom row against the row below (no wrap at the poles).
            if ry + 1 < RH {
                let ys = ry * c + c - 1;
                let south = (rx * c..(rx + 1) * c).any(|x| is_land(g.idx(x, ys)) && is_land(g.idx(x, ys + 1)));
                if south {
                    env.links[r] |= LINK_S;
                    env.links[r + RW] |= LINK_N;
                }
            }
        }
        env
    }

    /// Whether this environment has been built (it is empty right after loading a save).
    pub fn is_ready(&self) -> bool {
        self.land.len() == COUNT
    }

    /// The region containing world cell (`x`, `y`).
    pub fn region_of(&self, x: usize, y: usize) -> usize {
        ridx((x / self.cell) as isize, y / self.cell)
    }

    /// Calls `f` for each region a walking animal can reach from `r` in one step.
    // Rust: `impl FnMut(usize)` accepts any closure taking a region index; FnMut means the closure may change variables it captured.
    #[inline]
    pub fn for_walk_links(&self, r: usize, mut f: impl FnMut(usize)) {
        let (rx, ry) = rxy(r);
        let l = self.links[r];
        // Rust: `l & LINK_W != 0` tests whether that bit is set.
        if l & LINK_W != 0 {
            f(ridx(rx as isize - 1, ry));
        }
        if l & LINK_E != 0 {
            f(ridx(rx as isize + 1, ry));
        }
        if l & LINK_N != 0 {
            f(r - RW);
        }
        if l & LINK_S != 0 {
            f(r + RW);
        }
    }

    /// Calls `f` for each land region within two regions of `r` (a flier's hop),
    /// so fliers can cross straits up to two regions wide.
    #[inline]
    pub fn for_flight_links(&self, r: usize, mut f: impl FnMut(usize)) {
        let (rx, ry) = rxy(r);
        // Rust: `-2..=2` is an inclusive range of i32 values, -2 to 2.
        for dy in -2i32..=2 {
            let y = ry as i32 + dy;
            // Stop at the poles instead of wrapping north–south.
            if y < 0 || y >= RH as i32 {
                continue;
            }
            for dx in -2isize..=2 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let n = ridx(rx as isize + dx, y as usize);
                if self.land[n] > 0.0 {
                    f(n);
                }
            }
        }
    }
}
