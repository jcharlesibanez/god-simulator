//! World generation for God Simulator.
//!
//! Engine-independent and deterministic: the same [`WorldParams`] always
//! produce the same [`World`].

// Rust: `pub mod x;` declares a module whose code is in x.rs. lib.rs is the crate root; the game crate uses this one as a library.
pub mod biome;
pub mod climate;
pub mod features;
pub mod geology;
pub mod grid;
pub mod hydrology;
pub mod labels;
pub mod names;
pub mod noise;
pub mod render;
pub mod rivers;
pub mod rng;
pub mod save;
pub mod terrain;

// Re-export the types callers use most so they can write `worldgen::Biome` etc.
// Rust: `pub use` re-exports a name, so other crates can write worldgen::Biome instead of worldgen::biome::Biome.
pub use biome::Biome;
pub use features::{Feature, FeatureKind, NO_FEATURE};
pub use grid::Grid;

use serde::{Deserialize, Serialize};

// Map resolution presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
// Rust: an enum is a type that is exactly one of several variants. Unlike C enums, variants can also carry data (see Option/Result).
pub enum WorldSize {
    Small,
    Medium,
    Large,
}

impl WorldSize {
    // Every size, in order, for UI pickers.
    pub const ALL: [WorldSize; 3] = [WorldSize::Small, WorldSize::Medium, WorldSize::Large];

    // Grid (width, height) in cells; always 2:1 because the map spans 360° × 180°.
    pub fn dims(self) -> (usize, usize) {
        // Rust: `match` compares against each pattern in turn. It must be exhaustive — the compiler errors if a variant isn't handled, so adding a variant later can't be forgotten.
        match self {
            WorldSize::Small => (512, 256),
            WorldSize::Medium => (1024, 512),
            WorldSize::Large => (2048, 1024),
        }
    }

    // Human-readable name for menus.
    // Rust: &'static str is a borrowed string that lives for the whole program (a literal baked into the binary). 'static is a lifetime: how long a reference stays valid.
    pub fn label(self) -> &'static str {
        match self {
            WorldSize::Small => "Small (512×256)",
            WorldSize::Medium => "Medium (1024×512)",
            WorldSize::Large => "Large (2048×1024)",
        }
    }
}

// Everything needed to regenerate a world from scratch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldParams {
    pub seed: u64,
    pub size: WorldSize,
    /// Fraction of the surface (by area) below sea level.
    pub ocean_fraction: f32,
    // Number of tectonic plates.
    pub plates: u32,
    /// How many plates carry continental crust.
    pub continents: u32,
    /// Added to every cell's temperature (°C). Negative = ice-age world.
    pub temperature_offset: f32,
}

// Rust: implementing the Default trait (an interface) gives WorldParams::default(). A trait lists methods a type promises to provide.
impl Default for WorldParams {
    fn default() -> Self {
        // Roughly Earth-like defaults.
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

// A generated planet. Every Vec below has one entry per grid cell unless noted.
#[derive(Clone, Serialize, Deserialize)]
// Rust: String (used in Feature) is an owned, growable string; &str is a borrowed view of one.
pub struct World {
    pub params: WorldParams,
    pub grid: Grid,
    // The tectonic plates (one entry per plate, not per cell).
    pub plates: Vec<terrain::Plate>,
    // Which plate each cell belongs to.
    pub plate_of: Vec<u16>,
    /// Metres relative to sea level. The only field edited directly by the
    /// player; everything below is derived from it.
    pub elevation: Vec<f32>,
    // Mean temperature in °C.
    pub temperature: Vec<f32>,
    // Wetness in [0, 1].
    pub moisture: Vec<f32>,
    /// Elevation with depressions filled (lake surface level for lakes).
    pub surface: Vec<f32>,
    // Index of the cell water flows into (hydrology::NO_CELL for sinks like the sea).
    pub downstream: Vec<u32>,
    // Accumulated water flow through each cell.
    pub flow: Vec<f32>,
    // True where the cell is covered by a lake.
    pub lake: Vec<bool>,
    pub biome: Vec<Biome>,
    // Minimum flow for a cell to count as a river (scales with map size).
    pub river_threshold: f32,
    // Index into `features` for each cell (NO_FEATURE if none).
    pub feature_of: Vec<u32>,
    // Named geographic features: oceans, seas, lakes, continents, islands (one entry per feature).
    pub features: Vec<Feature>,
    /// Bumped on every edit; lets background recomputes detect stale input.
    pub edit_generation: u64,
    /// How many times derived data has been recomputed (salts new names).
    pub recompute_count: u64,
    /// What the land is made of (derived, like biomes). Saves from before
    /// Milestone 4 have none; [`World::ensure_geology`] fills it in.
    // Rust: #[serde(default)] lets older saves without this field load, with an empty Geology.
    #[serde(default)]
    pub geology: geology::Geology,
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

// Generate a world without progress reporting.
// Rust: `&mut |_, _| {}` is a closure that ignores both arguments and does nothing, passed as a mutable reference.
pub fn generate(params: &WorldParams) -> World {
    generate_with_progress(params, &mut |_, _| {})
}

/// `progress(stage_name, fraction_done)`.
pub fn generate_with_progress(
    params: &WorldParams,
    // Rust: `dyn FnMut` is a trait object — any closure, called through a pointer chosen at runtime. Unlike `impl FnMut`, one compiled function serves every closure type.
    progress: &mut dyn FnMut(&str, f32),
) -> World {
    let (w, h) = params.size.dims();
    let grid = Grid::new(w, h);
    let seed = params.seed;

    // Step 1: scatter plates and assign every cell to one.
    progress(STAGES[0], 0.0);
    let plates = terrain::make_plates(seed, params.plates as usize, params.continents as usize);
    let plate_of = terrain::assign_plates(&grid, seed, &plates);

    // Step 2: build elevation from plate type, plate collisions and noise.
    progress(STAGES[1], 0.15);
    let elevation = terrain::elevation(&grid, seed, &plate_of, &plates, params.ocean_fraction);

    // Assemble the world with placeholder derived fields; derive() fills them in.
    let n = grid.len();
    let mut world = World {
        // Rust: we only borrowed params, so to store it we need our own copy: .clone().
        params: params.clone(),
        // Rust: field shorthand; each value is moved into the struct. Grid is Copy so it's copied, but `plates` (a Vec) is moved — using it after this line would be a compile error.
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
        geology: Default::default(),
    };
    // Steps 3–6: climate, rivers, biomes, features (fresh names, nothing to keep).
    // Rust: `progress` is already a &mut, so it's passed along (reborrowed) as is.
    world.derive(progress, false);
    progress("Done", 1.0);
    world
}

impl World {
    // Sea (at or below sea level) or lake.
    #[inline]
    pub fn is_water(&self, i: usize) -> bool {
        self.elevation[i] <= 0.0 || self.lake[i]
    }

    #[inline]
    pub fn is_river(&self, i: usize) -> bool {
        // Meltwater under ice caps doesn't show as rivers.
        !self.is_water(i) && self.flow[i] >= self.river_threshold && self.biome[i] != Biome::IceCap
    }

    // The named feature a cell belongs to, if any.
    pub fn feature_at(&self, i: usize) -> Option<&Feature> {
        // `?` returns None for an out-of-range cell; `get` returns None for NO_FEATURE.
        // Rust: .get(i) returns Option<&T> instead of panicking when out of range. `?` returns None from this function early if the Option is None. `*` dereferences the &u32 to a u32.
        self.features.get(*self.feature_of.get(i)? as usize)
    }

    // Rust: `impl Into<String>` accepts anything convertible to a String, so callers can pass "text" (a &str) or a String.
    pub fn rename(&mut self, feature: u32, name: impl Into<String>) {
        // Rust: `if let` runs the block only if the pattern matches; get_mut gives a mutable reference to the element.
        if let Some(f) = self.features.get_mut(feature as usize) {
            let name = name.into();
            // Rust: shadowing — a new `name` variable replaces the old one. trim() returns a &str borrowing from the String above.
            let name = name.trim();
            // Ignore blank names; otherwise store it and mark it as player-chosen so recomputes keep it.
            if !name.is_empty() {
                // Rust: to_string() copies the borrowed &str into a new owned String the Feature can keep.
                f.name = name.to_string();
                f.custom_name = true;
            }
        }
    }

    /// Raises (`delta_m > 0`) or lowers terrain around cell (`cx`, `cy`) with
    /// a smooth falloff. Derived data becomes stale until
    /// [`World::recompute_derived`] is called.
    pub fn apply_brush(&mut self, cx: f32, cy: f32, radius: f32, delta_m: f32) {
        // Rust: Grid is Copy, so this copies it, letting us use g while self is being modified (borrowing self.grid would conflict).
        let g = self.grid;
        // Keep the radius at least half a cell so the brush always touches something.
        let r = radius.max(0.5);
        // Bounding box of the brush; rows are clamped to the map, columns are wrapped later.
        let y0 = (cy - r).floor().max(0.0) as isize;
        let y1 = (cy + r).ceil().min(g.height as f32 - 1.0) as isize;
        let x0 = (cx - r).floor() as isize;
        let x1 = (cx + r).ceil() as isize;
        for y in y0..=y1 {
            for xr in x0..=x1 {
                // Offset from the brush centre to this cell's centre.
                let dx = xr as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                // Squared distance as a fraction of the radius (1.0 = edge of the brush).
                let d2 = (dx * dx + dy * dy) / (r * r);
                if d2 >= 1.0 {
                    continue;
                }
                // Smooth falloff: full strength at the centre, zero at the rim.
                let fall = (1.0 - d2) * (1.0 - d2);
                let i = g.idx(g.wrap_x(xr), y as usize);
                // Rust: a mutable reference to one element; `*e` reads or writes through it.
                let e = &mut self.elevation[i];
                // Apply the change, clamped to a plausible range.
                *e = (*e + delta_m * fall).clamp(-9000.0, 9000.0);
                // Never leave a cell at exactly 0 (ambiguous land/sea).
                if e.abs() < 0.5 {
                    *e = 0.5f32.copysign(delta_m);
                }
            }
        }
        // Mark the world as edited so in-flight recomputes know they're out of date.
        self.edit_generation += 1;
    }

    /// Recomputes climate, hydrology, biomes and features from the current
    /// elevation, keeping feature names where features still overlap.
    pub fn recompute_derived(&mut self) {
        self.recompute_count += 1;
        self.derive(&mut |_, _| {}, true);
    }

    // Rebuild everything that depends on elevation.
    fn derive(&mut self, progress: &mut dyn FnMut(&str, f32), keep_names: bool) {
        let g = self.grid;
        let seed = self.params.seed;
        // Climate: temperature from latitude and altitude, then moisture carried by wind.
        progress(STAGES[2], 0.35);
        self.temperature =
            climate::temperature(&g, seed, &self.elevation, self.params.temperature_offset);
        self.moisture = climate::moisture(&g, seed, &self.elevation, &self.temperature);

        // Hydrology: fill basins into lakes, route water downhill, accumulate flow.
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

        // Biomes: classify every cell from its temperature, moisture and elevation.
        progress(STAGES[4], 0.75);
        // Rust: map over indices with a closure, then collect() the results into a Vec<Biome>.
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

        // Features: find connected bodies of water and land and name them.
        progress(STAGES[5], 0.85);
        let water: Vec<bool> = (0..g.len()).map(|i| self.is_water(i)).collect();
        let mut fm = features::detect(&g, seed, &water);
        // After an edit, carry old names over to the new features that overlap them.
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
        // Geology: rocks and deposits from tectonics, relief, climate and rivers.
        self.geology = geology::compute(self);
    }

    /// Computes the geology if this world doesn't have it yet (a save from
    /// before Milestone 4).
    pub fn ensure_geology(&mut self) {
        if !self.geology.is_ready(self.grid.len()) {
            self.geology = geology::compute(self);
        }
    }

    /// FNV-1a hash over the generated content, for determinism checks.
    pub fn content_hash(&self) -> u64 {
        // FNV-1a offset basis.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        // Fold each byte in: xor, then multiply by the FNV prime.
        // Rust: a closure that mutates the captured `h`, which is why `eat` must be declared `mut`.
        let mut eat = |b: &[u8]| {
            for &x in b {
                h ^= x as u64;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        // Hash the fields that capture the whole pipeline's output.
        // Rust: `for v in &vec` iterates by reference (v: &f32) without consuming the Vec.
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
        // Weight each cell by its true area so polar rows don't count extra.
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
// Rust: tests are in tests.rs, compiled only under `cargo test` because of #[cfg(test)].
mod tests;
