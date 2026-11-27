//! World generation for God Simulator.
//!
//! Engine-independent and deterministic: the same [`WorldParams`] always
//! produce the same [`World`].

pub mod biome;
pub mod climate;
pub mod features;
pub mod grid;
pub mod hydrology;
pub mod names;
pub mod noise;
pub mod render;
pub mod rng;
pub mod save;
pub mod terrain;

pub use biome::Biome;
pub use features::{Feature, FeatureKind, NO_FEATURE};
pub use grid::Grid;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldSize {
    Small,
    Medium,
    Large,
}

impl WorldSize {
    pub const ALL: [WorldSize; 3] = [WorldSize::Small, WorldSize::Medium, WorldSize::Large];

    pub fn dims(self) -> (usize, usize) {
        match self {
            WorldSize::Small => (512, 256),
            WorldSize::Medium => (1024, 512),
            WorldSize::Large => (2048, 1024),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WorldSize::Small => "Small (512×256)",
            WorldSize::Medium => "Medium (1024×512)",
            WorldSize::Large => "Large (2048×1024)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldParams {
    pub seed: u64,
    pub size: WorldSize,
    /// Fraction of the surface (by area) below sea level.
    pub ocean_fraction: f32,
    pub plates: u32,
    /// How many plates carry continental crust.
    pub continents: u32,
    /// Added to every cell's temperature (°C). Negative = ice-age world.
    pub temperature_offset: f32,
}

impl Default for WorldParams {
    fn default() -> Self {
        WorldParams {
            seed: 1,
            size: WorldSize::Medium,
            ocean_fraction: 0.66,
            plates: 16,
            continents: 6,
            temperature_offset: 0.0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct World {
    pub params: WorldParams,
    pub grid: Grid,
    pub plates: Vec<terrain::Plate>,
    pub plate_of: Vec<u16>,
    /// Metres relative to sea level. The only field edited directly by the
    /// player; everything below is derived from it.
    pub elevation: Vec<f32>,
    pub temperature: Vec<f32>,
    pub moisture: Vec<f32>,
    /// Elevation with depressions filled (lake surface level for lakes).
    pub surface: Vec<f32>,
    pub downstream: Vec<u32>,
    pub flow: Vec<f32>,
    pub lake: Vec<bool>,
    pub biome: Vec<Biome>,
    pub river_threshold: f32,
    pub feature_of: Vec<u32>,
    pub features: Vec<Feature>,
    /// Bumped on every edit; lets background recomputes detect stale input.
    pub edit_generation: u64,
    /// How many times derived data has been recomputed (salts new names).
    pub recompute_count: u64,
}

/// Generation stages reported to the progress callback.
pub const STAGES: [&str; 6] = [
    "Forming tectonic plates",
    "Raising mountains",
    "Simulating climate",
    "Carving rivers",
    "Growing biomes",
    "Charting & naming",
];

pub fn generate(params: &WorldParams) -> World {
    generate_with_progress(params, &mut |_, _| {})
}

/// `progress(stage_name, fraction_done)`.
pub fn generate_with_progress(
    params: &WorldParams,
    progress: &mut dyn FnMut(&str, f32),
) -> World {
    let (w, h) = params.size.dims();
    let grid = Grid::new(w, h);
    let seed = params.seed;

    progress(STAGES[0], 0.0);
    let plates = terrain::make_plates(seed, params.plates as usize, params.continents as usize);
    let plate_of = terrain::assign_plates(&grid, seed, &plates);

    progress(STAGES[1], 0.15);
    let elevation = terrain::elevation(&grid, seed, &plate_of, &plates, params.ocean_fraction);

    let n = grid.len();
    let mut world = World {
        params: params.clone(),
        grid,
        plates,
        plate_of,
        elevation,
        temperature: vec![0.0; n],
        moisture: vec![0.0; n],
        surface: vec![0.0; n],
        downstream: vec![hydrology::NO_CELL; n],
        flow: vec![0.0; n],
        lake: vec![false; n],
        biome: vec![Biome::Ocean; n],
        river_threshold: hydrology::river_threshold(&grid),
        feature_of: vec![NO_FEATURE; n],
        features: Vec::new(),
        edit_generation: 0,
        recompute_count: 0,
    };
    world.derive(progress, false);
    progress("Done", 1.0);
    world
}

impl World {
    #[inline]
    pub fn is_water(&self, i: usize) -> bool {
        self.elevation[i] <= 0.0 || self.lake[i]
    }

    #[inline]
    pub fn is_river(&self, i: usize) -> bool {
        // Meltwater under ice caps doesn't show as rivers.
        !self.is_water(i) && self.flow[i] >= self.river_threshold && self.biome[i] != Biome::IceCap
    }

    pub fn feature_at(&self, i: usize) -> Option<&Feature> {
        self.features.get(*self.feature_of.get(i)? as usize)
    }

    pub fn rename(&mut self, feature: u32, name: impl Into<String>) {
        if let Some(f) = self.features.get_mut(feature as usize) {
            let name = name.into();
            let name = name.trim();
            if !name.is_empty() {
                f.name = name.to_string();
                f.custom_name = true;
            }
        }
    }

    /// Raises (`delta_m > 0`) or lowers terrain around cell (`cx`, `cy`) with
    /// a smooth falloff. Derived data becomes stale until
    /// [`World::recompute_derived`] is called.
    pub fn apply_brush(&mut self, cx: f32, cy: f32, radius: f32, delta_m: f32) {
        let g = self.grid;
        let r = radius.max(0.5);
        let y0 = (cy - r).floor().max(0.0) as isize;
        let y1 = (cy + r).ceil().min(g.height as f32 - 1.0) as isize;
        let x0 = (cx - r).floor() as isize;
        let x1 = (cx + r).ceil() as isize;
        for y in y0..=y1 {
            for xr in x0..=x1 {
                let dx = xr as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d2 = (dx * dx + dy * dy) / (r * r);
                if d2 >= 1.0 {
                    continue;
                }
                let fall = (1.0 - d2) * (1.0 - d2);
                let i = g.idx(g.wrap_x(xr), y as usize);
                let e = &mut self.elevation[i];
                *e = (*e + delta_m * fall).clamp(-9000.0, 9000.0);
                // Never leave a cell at exactly 0 (ambiguous land/sea).
                if e.abs() < 0.5 {
                    *e = 0.5f32.copysign(delta_m);
                }
            }
        }
        self.edit_generation += 1;
    }

    /// Recomputes climate, hydrology, biomes and features from the current
    /// elevation, keeping feature names where features still overlap.
    pub fn recompute_derived(&mut self) {
        self.recompute_count += 1;
        self.derive(&mut |_, _| {}, true);
    }

    fn derive(&mut self, progress: &mut dyn FnMut(&str, f32), keep_names: bool) {
        let g = self.grid;
        let seed = self.params.seed;
        progress(STAGES[2], 0.35);
        self.temperature =
            climate::temperature(&g, seed, &self.elevation, self.params.temperature_offset);
        self.moisture = climate::moisture(&g, seed, &self.elevation, &self.temperature);

        progress(STAGES[3], 0.55);
        let hydro = hydrology::compute(&g, &self.elevation, &self.moisture);
        self.surface = hydro.surface;
        self.downstream = hydro.downstream;
        self.flow = hydro.flow;
        self.lake = hydro.lake;
        // Lakes are fresh water: wet their surroundings' moisture view.
        for i in 0..g.len() {
            if self.lake[i] {
                self.moisture[i] = 1.0;
            }
        }

        progress(STAGES[4], 0.75);
        self.biome = (0..g.len())
            .map(|i| {
                biome::classify(
                    self.temperature[i],
                    self.moisture[i],
                    self.elevation[i],
                    self.lake[i],
                )
            })
            .collect();

        progress(STAGES[5], 0.85);
        let water: Vec<bool> = (0..g.len()).map(|i| self.is_water(i)).collect();
        let mut fm = features::detect(&g, seed, &water);
        if keep_names && !self.features.is_empty() {
            features::inherit_names(
                &mut fm,
                &self.feature_of,
                &self.features,
                seed,
                self.recompute_count,
            );
        }
        self.feature_of = fm.feature_of;
        self.features = fm.features;
    }

    /// FNV-1a hash over the generated content, for determinism checks.
    pub fn content_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: &[u8]| {
            for &x in b {
                h ^= x as u64;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for v in &self.elevation {
            eat(&v.to_le_bytes());
        }
        for v in &self.moisture {
            eat(&v.to_le_bytes());
        }
        for v in &self.feature_of {
            eat(&v.to_le_bytes());
        }
        for f in &self.features {
            eat(f.name.as_bytes());
        }
        h
    }

    /// Fraction of the surface area that is water (sea + lakes).
    pub fn water_fraction(&self) -> f64 {
        let g = self.grid;
        let mut water = 0.0;
        let mut total = 0.0;
        for i in 0..g.len() {
            let w = g.weight(g.xy(i).1);
            total += w;
            if self.is_water(i) {
                water += w;
            }
        }
        water / total
    }
}

#[cfg(test)]
mod tests;
