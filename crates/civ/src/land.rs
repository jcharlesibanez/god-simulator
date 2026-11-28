//! The lie of the land, region by region: the things a people's life depends
//! on that don't change from year to year. How much land is flat enough to
//! farm, open enough to graze, how much of it is coast or river, which rocks
//! and deposits lie in it, which plants grow there, where the best spot for a
//! town is, and which other coasts can be reached by sea.
//!
//! Civilisation runs on the same 128 × 64 regions as life (see `life::env`).
//! All of this is rebuilt from the world, never saved.

use life::env::{self, COUNT, RH, RW};
use life::Env;
use std::collections::VecDeque;
use worldgen::geology::NO_MINERAL;
use worldgen::{Biome, World};

/// "No cell" for regions without a settlement site.
pub const NO_CELL: u32 = u32::MAX;
/// Farthest sea crossing tracked, in regions.
pub const MAX_SEA_HOPS: u8 = 14;

/// Broad kinds of plant cover; each landmass grows its own plants of each kind.
// Rust: `#[repr(u8)]` stores the enum as a single byte, and `as u8` turns a variant into that number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Flora {
    TropicalForest,
    TemperateForest,
    BorealForest,
    Grassland,
    Savanna,
    Scrub,
    Desert,
    Tundra,
}

impl Flora {
    pub const ALL: [Flora; 8] = [
        Flora::TropicalForest,
        Flora::TemperateForest,
        Flora::BorealForest,
        Flora::Grassland,
        Flora::Savanna,
        Flora::Scrub,
        Flora::Desert,
        Flora::Tundra,
    ];

    /// The plant cover of a biome (None for water and ice).
    pub fn of(b: Biome) -> Option<Flora> {
        // Rust: a match returning Option; `=> None` for biomes with no plants worth naming.
        match b {
            Biome::TropicalRainforest | Biome::TropicalSeasonalForest => Some(Flora::TropicalForest),
            Biome::TemperateForest | Biome::TemperateRainforest => Some(Flora::TemperateForest),
            Biome::Taiga => Some(Flora::BorealForest),
            Biome::TemperateGrassland => Some(Flora::Grassland),
            Biome::Savanna => Some(Flora::Savanna),
            Biome::Shrubland => Some(Flora::Scrub),
            Biome::Desert => Some(Flora::Desert),
            Biome::Tundra | Biome::Alpine => Some(Flora::Tundra),
            Biome::IceCap | Biome::Ocean | Biome::SeaIce | Biome::Lake => None,
        }
    }

    /// Words for prompts and descriptions.
    pub fn phrase(self) -> &'static str {
        match self {
            Flora::TropicalForest => "tropical forest",
            Flora::TemperateForest => "temperate woodland",
            Flora::BorealForest => "cold conifer forest",
            Flora::Grassland => "grassland",
            Flora::Savanna => "savanna",
            Flora::Scrub => "scrubland",
            Flora::Desert => "desert",
            Flora::Tundra => "tundra",
        }
    }

    /// Whether trees grow here (so it has a wood).
    pub fn wooded(self) -> bool {
        matches!(self, Flora::TropicalForest | Flora::TemperateForest | Flora::BorealForest | Flora::Savanna | Flora::Scrub)
    }
}

/// Per-region facts for the civilisation simulation.
#[derive(Clone, Default)]
pub struct Land {
    /// World cells per region side (as `Env::cell`).
    pub cell: usize,
    /// Land area in km².
    pub km2: Vec<f32>,
    /// Share of the land next to the sea.
    pub coast: Vec<f32>,
    /// Rivers: 0 (none) to 1 (great rivers), by share of land and their size.
    pub river: Vec<f32>,
    /// Share of the land flat and mild enough to plough (before water is considered).
    pub arable: Vec<f32>,
    /// Share of the land open enough to graze.
    pub pasture: Vec<f32>,
    /// Rough terrain, 0 (plains) to 1 (high mountains).
    pub rugged: Vec<f32>,
    /// Best cell for a settlement (world cell index), or NO_CELL.
    pub site: Vec<u32>,
    /// Minerals present: (mineral index, share of the region's land).
    pub minerals: Vec<Vec<(u8, f32)>>,
    /// Main plant cover (None for barren regions).
    pub flora: Vec<Option<Flora>>,
    /// Coastal regions reachable over water, with the crossing in regions.
    pub sea: Vec<Vec<(u32, u8)>>,
    /// Absolute latitude of the region's centre, in degrees.
    pub lat: Vec<f32>,
    /// Copied from life's environment: mean temperature (°C), moisture (0–1),
    /// tree cover (0–1), the landmass (world feature id) and walking links.
    pub temp: Vec<f32>,
    pub moist: Vec<f32>,
    pub cover: Vec<f32>,
    pub landmass: Vec<u32>,
    pub links: Vec<u8>,
}

impl Land {
    pub fn is_ready(&self) -> bool {
        self.km2.len() == COUNT
    }

    /// Calls `f` for each region reachable from `r` in one step over land.
    // Rust: same idea as `Env::for_walk_links`, on Land's own copy of the links.
    #[inline]
    pub fn for_walk(&self, r: usize, mut f: impl FnMut(usize)) {
        let (rx, ry) = env::rxy(r);
        let l = self.links[r];
        if l & env::LINK_W != 0 {
            f(env::ridx(rx as isize - 1, ry));
        }
        if l & env::LINK_E != 0 {
            f(env::ridx(rx as isize + 1, ry));
        }
        if l & env::LINK_N != 0 {
            f(r - RW);
        }
        if l & env::LINK_S != 0 {
            f(r + RW);
        }
    }

    /// Surveys every region of `world` (`env` is life's summary of the same world).
    pub fn survey(world: &World, env: &Env) -> Land {
        let g = world.grid;
        let c = env.cell;
        let geo = &world.geology;
        let thr = world.river_threshold;
        let mut land = Land {
            cell: c,
            km2: vec![0.0; COUNT],
            coast: vec![0.0; COUNT],
            river: vec![0.0; COUNT],
            arable: vec![0.0; COUNT],
            pasture: vec![0.0; COUNT],
            rugged: vec![0.0; COUNT],
            site: vec![NO_CELL; COUNT],
            // Rust: `vec![Vec::new(); n]` clones an empty Vec n times.
            minerals: vec![Vec::new(); COUNT],
            flora: vec![None; COUNT],
            sea: vec![Vec::new(); COUNT],
            lat: vec![0.0; COUNT],
            // Rust: `.clone()` copies life's Vecs, so Land owns its data and doesn't borrow Env.
            temp: env.temp.clone(),
            moist: env.moist.clone(),
            cover: env.cover.clone(),
            landmass: env.landmass.clone(),
            links: env.links.clone(),
        };
        // Regions with open sea, for crossings.
        let mut sea_region = vec![false; COUNT];
        for r in 0..COUNT {
            let (rx, ry) = env::rxy(r);
            land.lat[r] = g.lat_deg(ry * c + c / 2).abs() as f32;
            land.km2[r] = env.area[r] * env.land[r] * life::species::REGION_KM2 as f32;
            let cells = &env.land_cells[r];
            let n = cells.len();
            // Any sea cell makes the region passable by boat.
            'scan: for y in ry * c..(ry + 1) * c {
                for x in rx * c..(rx + 1) * c {
                    let i = g.idx(x, y);
                    if world.elevation[i] <= 0.0 && !world.lake[i] && world.biome[i] != Biome::SeaIce {
                        sea_region[r] = true;
                        // Rust: a labelled `break 'scan` leaves both loops at once.
                        break 'scan;
                    }
                }
            }
            if n == 0 {
                continue;
            }
            let (mut coast, mut river, mut arable, mut pasture, mut rugged) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            // Counts per mineral (bedrock and deposits), and per plant cover.
            let mut counts = [0u32; 256];
            let mut flora = [0u32; 8];
            let mut best = (f32::MIN, NO_CELL);
            let centre = ((rx * c) as f32 + c as f32 / 2.0, (ry * c) as f32 + c as f32 / 2.0);
            for &ci in cells {
                let i = ci as usize;
                let e = world.elevation[i];
                // Relief and coast from the four neighbours.
                let mut relief = 0.0f32;
                let mut at_sea = false;
                let mut at_lake = false;
                g.for_n4(i, |j| {
                    relief = relief.max((world.elevation[j].max(0.0) - e).abs());
                    at_sea |= world.elevation[j] <= 0.0 && !world.lake[j];
                    at_lake |= world.lake[j];
                });
                let flow = world.flow[i];
                // Rivers count more the bigger they are.
                let rv = if flow >= thr && world.biome[i] != Biome::IceCap { (0.5 + 0.25 * (flow / thr).ln()).min(1.5) } else { 0.0 };
                river += rv;
                coast += at_sea as u8 as f32;
                let b = world.biome[i];
                let t = world.temperature[i];
                let flat = (1.0 - relief / 500.0).clamp(0.0, 1.0) * (1.0 - (e - 1500.0).max(0.0) / 1500.0).clamp(0.0, 1.0);
                let warm = ((t - 0.0) / 8.0).clamp(0.0, 1.0);
                let farmable = !matches!(b, Biome::IceCap | Biome::Alpine);
                if farmable {
                    arable += flat * warm;
                }
                if env::tree_cover(b) < 0.45 && farmable {
                    pasture += (1.0 - relief / 900.0).clamp(0.0, 1.0);
                }
                rugged += (relief / 900.0 + e / 5000.0).min(1.0);
                if let Some(f) = Flora::of(b) {
                    flora[f as usize] += 1;
                }
                if geo.bedrock.len() == g.len() {
                    if geo.bedrock[i] != NO_MINERAL {
                        counts[geo.bedrock[i] as usize] += 1;
                    }
                    if geo.deposit[i] != NO_MINERAL {
                        counts[geo.deposit[i] as usize] += 1;
                    }
                }
                // Where would a town grow? By a big river, on the coast or a lake, on good flat land, near the middle.
                if farmable && e < 2600.0 {
                    let (x, y) = g.xy(i);
                    let d = ((x as f32 + 0.5 - centre.0).powi(2) + (y as f32 + 0.5 - centre.1).powi(2)).sqrt() / c as f32;
                    let fert = env::productivity(t, world.moisture[i], b);
                    let score = 2.0 * rv + 1.1 * at_sea as u8 as f32 + 0.6 * at_lake as u8 as f32 + 1.2 * fert
                        - e / 2500.0
                        - relief / 400.0
                        - 0.9 * d
                        // A tiny, stable tie-breaker so equal scores don't depend on iteration order.
                        + (i % 97) as f32 * 1e-5;
                    if score > best.0 {
                        best = (score, ci);
                    }
                }
            }
            let nf = n as f32;
            land.coast[r] = coast / nf;
            land.river[r] = (river / nf * 3.0).min(1.0);
            land.arable[r] = arable / nf;
            land.pasture[r] = pasture / nf;
            land.rugged[r] = rugged / nf;
            land.site[r] = best.1;
            land.minerals[r] = counts
                .iter()
                .enumerate()
                .filter(|&(_, &k)| k > 0)
                .map(|(m, &k)| (m as u8, k as f32 / nf))
                .collect();
            // Rust: `max_by_key` over (index, count) pairs; `filter` drops regions with no plants at all.
            land.flora[r] = flora
                .iter()
                .enumerate()
                .filter(|&(_, &k)| k > 0)
                .max_by_key(|&(_, &k)| k)
                .map(|(f, _)| Flora::ALL[f]);
        }
        // Sea crossings: from every coastal region, a breadth-first search over sea regions.
        let coastal: Vec<usize> = (0..COUNT).filter(|&r| land.km2[r] > 0.0 && sea_region[r]).collect();
        let mut dist = vec![u8::MAX; COUNT];
        let mut touched: Vec<usize> = Vec::new();
        for &start in &coastal {
            // Reset only the regions the last search touched (cheaper than refilling the whole Vec).
            for &t in &touched {
                dist[t] = u8::MAX;
            }
            touched.clear();
            let mut q = VecDeque::from([start]);
            dist[start] = 0;
            touched.push(start);
            let mut found: Vec<(u32, u8)> = Vec::new();
            while let Some(r) = q.pop_front() {
                let d = dist[r];
                if d >= MAX_SEA_HOPS {
                    continue;
                }
                let (rx, ry) = env::rxy(r);
                // Rust: an array of neighbour coordinates; `filter_map` drops the ones off the poles.
                let nbrs = [
                    Some(env::ridx(rx as isize - 1, ry)),
                    Some(env::ridx(rx as isize + 1, ry)),
                    if ry > 0 { Some(r - RW) } else { None },
                    if ry + 1 < RH { Some(r + RW) } else { None },
                ];
                for nb in nbrs.into_iter().flatten() {
                    if dist[nb] != u8::MAX {
                        continue;
                    }
                    // Boats travel through sea regions; any coast they touch is a landing.
                    if sea_region[nb] {
                        dist[nb] = d + 1;
                        touched.push(nb);
                        if land.km2[nb] > 0.0 {
                            found.push((nb as u32, d + 1));
                        }
                        q.push_back(nb);
                    }
                }
            }
            // Keep the nearest few dozen landings.
            found.sort_by_key(|&(r, d)| (d, r));
            found.truncate(48);
            land.sea[start] = found;
        }
        land
    }
}
