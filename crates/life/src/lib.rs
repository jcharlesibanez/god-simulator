//! Life for God Simulator: plants, animals, and their evolution.
//!
//! Engine-independent and deterministic like `worldgen`: the same world and
//! the same player actions always give the same history.
//!
//! The model in brief:
//! - The map is divided into 128 × 64 **regions** ([`env`]). Each has a
//!   climate, tree cover, and a plant carrying capacity taken from the world.
//! - Each **species** ([`species`]) has heritable traits and a biomass density
//!   in every region. Each year ([`dynamics`]) plants regrow, herbivores
//!   graze, predators hunt animals of a suitable size, populations grow when
//!   well fed in a climate that suits them, and some individuals disperse.
//!   Walkers spread over land, fliers can hop short stretches of sea.
//! - Every few decades ([`evolution`]) species adapt to where they live, and
//!   isolated or climatically stretched populations split into new species.

// Rust: each `pub mod` makes a file a public module of this library crate, so the game can use e.g. `life::species::Traits`.
pub mod dynamics;
pub mod env;
pub mod evolution;
pub mod genesis;
pub mod naming;
pub mod people;
pub mod render;
pub mod save;
pub mod species;

pub use env::Env;
pub use people::{People, PlaceError};
pub use species::{Diet, Extinction, Species, Traits};

use env::COUNT;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use worldgen::{Grid, NO_FEATURE, World};

/// Something notable that happened, for the history list.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub year: u64,
    pub kind: EventKind,
}

// Rust: enum variants with named fields ("struct-like variants"); each variant can carry different data.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EventKind {
    Speciation { parent: u32, child: u32 },
    Extinction { species: u32, cause: Extinction },
    /// The player placed their people on these lands.
    Arrival { species: u32, lands: Vec<String> },
}

/// All life on a planet.
#[derive(Clone, Serialize, Deserialize)]
pub struct Biosphere {
    /// The world seed, so evolution's random choices are reproducible.
    pub seed: u64,
    /// Years since the player's history began.
    pub year: u64,
    /// Every species that ever lived, indexed by id (extinct ones included).
    pub species: Vec<Species>,
    /// Plant biomass per region.
    pub plants: Vec<f32>,
    /// History, oldest first (only the most recent entries are kept).
    pub events: Vec<Event>,
    /// Regional environment; rebuilt from the world, not saved.
    #[serde(skip)]
    pub env: Env,
    /// Landmass names by feature id, for "native to ..." text; rebuilt, not saved.
    #[serde(skip)]
    place_names: HashMap<u32, String>,
    /// Bumped whenever anything changes, so the UI knows when to redraw overlays.
    #[serde(skip)]
    pub changes: u64,
    /// Share of each region's wild plant cover cleared for fields and towns
    /// (set by the civilisation simulation; empty before there is one).
    #[serde(default)]
    pub cleared: Vec<f32>,
}

/// Most history entries kept.
const MAX_EVENTS: usize = 2000;

impl Biosphere {
    /// A biosphere with no life yet (see [`genesis::genesis`] to populate one).
    pub fn empty(seed: u64) -> Biosphere {
        Biosphere {
            seed,
            year: 0,
            species: Vec::new(),
            plants: vec![0.0; COUNT],
            events: Vec::new(),
            // Rust: Default::default() picks the type's default from context (here an empty Env and an empty HashMap).
            env: Default::default(),
            place_names: Default::default(),
            changes: 0,
            cleared: Vec::new(),
        }
    }

    /// Populates a fresh world: founders on every landmass, then a few
    /// centuries of prehistory.
    pub fn generate(world: &World, progress: &mut dyn FnMut(&str, f32)) -> Biosphere {
        genesis::genesis(world, progress)
    }

    /// Rebuilds the regional environment after the world changes (terrain
    /// edits, or after loading). Life in regions that became sea dies out.
    pub fn refresh_env(&mut self, world: &World) {
        self.env = Env::from_world(world);
        // Rust: collect() can build a HashMap from an iterator of (key, value) pairs.
        self.place_names =
            world.features.iter().filter(|f| !f.kind.is_water()).map(|f| (f.id, f.name.clone())).collect();
        if self.plants.len() != COUNT {
            self.plants = self.env.capacity.iter().map(|c| c * 0.8).collect();
        }
        // Rust: iter_mut().zip() walks two collections together, one mutably.
        for (p, &cap) in self.plants.iter_mut().zip(&self.env.capacity) {
            *p = p.min(cap);
        }
        // Rust: `let env = &self.env;` borrows one field while the loop mutably borrows another (self.species); the compiler allows it because the fields are distinct.
        let env = &self.env;
        for s in self.species.iter_mut().filter(|s| s.is_alive()) {
            s.refresh_suit(env);
            for r in 0..COUNT {
                if env.land[r] <= 0.0 {
                    s.pop[r] = 0.0;
                }
            }
        }
        self.changes += 1;
    }

    /// Advances one year. Does nothing until the environment has been built.
    pub fn tick(&mut self) {
        if !self.env.is_ready() {
            return;
        }
        dynamics::step(self);
        self.year += 1;
        if self.year.is_multiple_of(evolution::EVERY) {
            evolution::evolve(self);
        }
        // Keep only the most recent history.
        if self.events.len() > MAX_EVENTS {
            // Rust: drain(..n) removes the first n elements (they're dropped here since we don't use the returned iterator).
            let extra = self.events.len() - MAX_EVENTS;
            self.events.drain(..extra);
        }
        self.changes += 1;
    }

    /// Name of the landmass a region belongs to.
    pub fn place_name(&self, r: usize) -> String {
        let lm = self.env.landmass.get(r).copied().unwrap_or(NO_FEATURE);
        // Rust: HashMap::get returns Option<&String>; cloned() makes an owned copy, and unwrap_or_else supplies a fallback.
        self.place_names.get(&lm).cloned().unwrap_or_else(|| "uncharted lands".into())
    }

    /// Living species.
    // Rust: `impl Iterator<Item = &Species>` returns "some iterator type" without naming it; the '_ lifetime says it borrows from self.
    pub fn living(&self) -> impl Iterator<Item = &Species> + '_ {
        self.species.iter().filter(|s| s.is_alive())
    }

    /// Kills life around world cell (`cx`, `cy`) within `radius` cells. Each
    /// call removes up to `strength` (0–1) of the animals at the centre, less
    /// toward the rim. With `only`, just that species is struck.
    pub fn smite(&mut self, grid: &Grid, cx: f32, cy: f32, radius: f32, strength: f32, only: Option<u32>) {
        if !self.env.is_ready() {
            return;
        }
        let hits = self.brush_hits(grid, cx, cy, radius);
        // A brush wider than the map would list some regions twice; that only makes it stronger.
        let year = self.year;
        for s in self.species.iter_mut().filter(|s| s.is_alive()) {
            // Rust: `only.is_some_and(|id| id != s.id)` is true when a target was given and this isn't it.
            // Managed populations (the civilised people) aren't touched here; their own simulation handles them.
            if only.is_some_and(|id| id != s.id) || s.managed {
                continue;
            }
            let mut struck = false;
            for &(r, frac) in &hits {
                if s.pop[r] > 0.0 {
                    s.pop[r] *= (1.0 - strength * frac).max(0.0);
                    struck = true;
                }
            }
            if struck {
                s.smitten = Some(year);
            }
        }
        self.changes += 1;
    }

    /// The regions a round brush at world cell (`cx`, `cy`) touches, each with
    /// the brush's average strength over its land (0–1, fading to the rim).
    pub fn brush_hits(&self, grid: &Grid, cx: f32, cy: f32, radius: f32) -> Vec<(usize, f32)> {
        if !self.env.is_ready() {
            return Vec::new();
        }
        let c = self.env.cell as f32;
        let r2 = radius.max(0.5);
        // Regions overlapping the brush's bounding box (columns wrap later).
        let rx0 = ((cx - r2) / c).floor() as isize;
        let rx1 = ((cx + r2) / c).floor() as isize;
        let ry0 = ((cy - r2) / c).floor().max(0.0) as usize;
        let ry1 = (((cy + r2) / c).floor() as usize).min(env::RH - 1);
        let mut hits: Vec<(usize, f32)> = Vec::new();
        for ry in ry0..=ry1 {
            for rx in rx0..=rx1 {
                let r = env::ridx(rx, ry);
                let cells = &self.env.land_cells[r];
                if cells.is_empty() {
                    continue;
                }
                // Average brush strength over the region's land (smooth falloff to the rim).
                let mut sum = 0.0;
                for &i in cells {
                    let (x, y) = grid.xy(i as usize);
                    let dx = grid.dx(cx, x as f32 + 0.5);
                    let dy = y as f32 + 0.5 - cy;
                    let d2 = (dx * dx + dy * dy) / (r2 * r2);
                    if d2 < 1.0 {
                        sum += (1.0 - d2) * (1.0 - d2);
                    }
                }
                let frac = sum / cells.len() as f32;
                if frac > 0.0 {
                    hits.push((r, frac));
                }
            }
        }
        hits
    }

    /// Wipes out a whole species at once.
    pub fn exterminate(&mut self, id: u32) {
        let year = self.year;
        // Rust: a "let chain": `if let PATTERN = x && cond && let ...` runs the block only when every pattern matches and every condition holds (one `if` instead of nested ones).
        if let Some(s) = self.species.get_mut(id as usize)
            && s.is_alive() {
                s.extinct = Some((year, Extinction::Smitten));
                s.pop = Vec::new();
                s.suit = Vec::new();
                s.total = 0.0;
                s.range = 0;
                self.events.push(Event { year, kind: EventKind::Extinction { species: id, cause: Extinction::Smitten } });
                self.changes += 1;
            }
    }

    pub fn rename(&mut self, id: u32, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(s) = self.species.get_mut(id as usize) {
            s.name = name.to_string();
            s.custom_name = true;
            self.changes += 1;
        }
    }

    /// Number of species present in each region.
    pub fn richness(&self) -> Vec<f32> {
        let mut out = vec![0.0f32; COUNT];
        for s in self.living() {
            for r in 0..COUNT {
                if s.pop[r] > self.env.present[r] {
                    out[r] += 1.0;
                }
            }
        }
        out
    }

    /// The `n` most abundant species in region `r`, as (id, density), most abundant first.
    pub fn top_at(&self, r: usize, n: usize) -> Vec<(u32, f32)> {
        let mut v: Vec<(u32, f32)> =
            self.living().filter(|s| s.pop[r] > self.env.present[r]).map(|s| (s.id, s.pop[r])).collect();
        // Rust: sort_by with a comparison closure; b-vs-a sorts descending, and total_cmp orders floats.
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.truncate(n);
        v
    }

    /// Rough head count of a species.
    pub fn head_count(&self, s: &Species) -> f64 {
        if !s.is_alive() {
            return 0.0;
        }
        s.total as f64 * species::KG_PER_UNIT / s.traits.mass_kg as f64
    }

    /// Area of a species' range in km².
    pub fn range_km2(&self, s: &Species) -> f64 {
        if !s.is_alive() || !self.env.is_ready() {
            return 0.0;
        }
        // Rust: (0..COUNT).filter(..).map(..).sum::<f64>() adds the land area of every occupied region.
        (0..COUNT)
            .filter(|&r| s.pop[r] > self.env.present[r])
            .map(|r| (self.env.area[r] * self.env.land[r]) as f64 * species::REGION_KM2)
            .sum::<f64>()
    }

    /// Whether `s` is present in region `r`.
    pub fn present(&self, s: &Species, r: usize) -> bool {
        s.is_alive() && self.env.is_ready() && s.pop[r] > self.env.present[r]
    }
}

#[cfg(test)]
mod tests;
