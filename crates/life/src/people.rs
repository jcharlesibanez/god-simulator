//! Your people: the intelligent species the player draws and places in the
//! world, on one or several homelands.
//!
//! In the life simulation they are a species like any other, with traits the
//! player chose: they eat, spread, adapt to new climates and can be smitten.
//! A few things set them apart:
//! - They forage better than animals and are hard prey ([`FORAGING_SKILL`],
//!   [`PREDATION`]): an intelligent species with tools, fire and numbers.
//! - They never split into new species. Bands cut off on different continents
//!   stay one people, which Milestone 4 turns into separate cultures.
//! - They carry a [`People`] record: the player's sketch, the painted portrait,
//!   the map icon and the description, all saved with the world.

use crate::env::{COUNT, Env};
use crate::species::{Species, Traits};
use crate::{Biosphere, Event, EventKind, naming};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use worldgen::NO_FEATURE;
use worldgen::rng::Rng;

/// What the player made: images and words. Attached to the species as `Species::people`.
// Rust: Default lets a test or a fallback build an empty record with `People::default()`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct People {
    /// The player's own description, also used as the painting prompt.
    pub description: String,
    /// PNG images: the sketch as drawn, the chosen portrait, and the map icon
    /// (the portrait cut out of its paper, with a transparent background).
    // Rust: `#[serde(with = "serde_bytes")]` stores a Vec<u8> as one compact binary blob instead of a list of numbers.
    #[serde(with = "serde_bytes")]
    pub sketch_png: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub portrait_png: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub icon_png: Vec<u8>,
    /// Whether the AI painted the portrait (false: the sketch itself is the portrait).
    pub painted: bool,
    /// Names of the lands they were placed on, for their story.
    pub homelands: Vec<String>,
}

/// Why the player's people couldn't be placed.
// Rust: PartialEq lets tests compare errors with assert_eq!.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceError {
    /// No homeland was chosen.
    NoHomeland,
    /// A chosen region is sea, ice or otherwise barren.
    Barren(usize),
    /// Only one living people at a time.
    AlreadyPresent(String),
    /// The environment hasn't been built yet.
    NotReady,
}

// Rust: implementing Display makes the error printable with {} (and .to_string()), so the UI can show it.
impl std::fmt::Display for PlaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Rust: write! formats into the Formatter, like format! but without allocating a String.
        match self {
            PlaceError::NoHomeland => write!(f, "choose at least one homeland"),
            PlaceError::Barren(_) => write!(f, "nothing can live there"),
            PlaceError::AlreadyPresent(n) => write!(f, "the {n} already walk this world"),
            PlaceError::NotReady => write!(f, "life is still being generated"),
        }
    }
}

/// How much better the people forage than an animal equally suited to a
/// place: when plant food is shared out among the species in a region, theirs
/// counts this many times over. It is a bigger share of the same food, taken
/// from their competitors, not food from nowhere.
pub const FORAGING_SKILL: f32 = 1.3;
/// Predators take this fraction of what they would take of an animal their size.
pub const PREDATION: f32 = 0.3;

/// How far (in regions, over land) from each homeland the first bands spread.
const HOME_RADIUS: u32 = 1;

/// Reasonable starting traits for a people living in `homes`: a medium-sized,
/// social omnivore at home in the homelands' average climate. The player
/// adjusts them from there.
pub fn suggested_traits(env: &Env, homes: &[usize]) -> Traits {
    let mut t = Traits {
        mass_kg: 60.0,
        carnivory: 0.4,
        temp_opt: 18.0,
        temp_tol: 9.0,
        moist_opt: 0.5,
        moist_tol: 0.3,
        forest: 0.4,
        flight: false,
        sociality: 0.75,
        temperament: 0.5,
        color: [170, 120, 90],
    };
    suit_to(env, homes, &mut t);
    t
}

/// Sets climate and habitat preferences to the homelands' average conditions,
/// and widens the tolerances enough to cover all of them.
pub fn suit_to(env: &Env, homes: &[usize], t: &mut Traits) {
    // Rust: `homes.iter().filter(...)` skips regions outside the map or at sea; `copied()` turns &usize items into usize.
    let land: Vec<usize> = homes.iter().copied().filter(|&r| r < COUNT && env.land[r] > 0.0).collect();
    if land.is_empty() {
        return;
    }
    let n = land.len() as f32;
    let temp = land.iter().map(|&r| env.temp[r]).sum::<f32>() / n;
    let moist = land.iter().map(|&r| env.moist[r]).sum::<f32>() / n;
    let cover = land.iter().map(|&r| env.cover[r]).sum::<f32>() / n;
    // The widest spread from the mean among the homelands.
    // Rust: fold starts at 0.0 and keeps the larger value at each step (a max over floats).
    let temp_spread = land.iter().fold(0.0f32, |m, &r| m.max((env.temp[r] - temp).abs()));
    let moist_spread = land.iter().fold(0.0f32, |m, &r| m.max((env.moist[r] - moist).abs()));
    t.temp_opt = temp;
    t.moist_opt = moist.clamp(0.0, 1.0);
    t.forest = cover.clamp(0.0, 1.0);
    // Every homeland ends up within about one tolerance of the ideal (where suitability is still ~0.6).
    t.temp_tol = t.temp_tol.max(temp_spread * 1.1).clamp(2.5, 14.0);
    t.moist_tol = t.moist_tol.max(moist_spread * 1.1).clamp(0.08, 0.45);
}

/// Average suitability of `homes` for traits `t` (0–1), so the UI can warn
/// when the player's people would struggle there.
pub fn fit(env: &Env, homes: &[usize], t: &Traits) -> f32 {
    if homes.is_empty() || !env.is_ready() {
        return 0.0;
    }
    homes.iter().map(|&r| t.suitability(env, r)).sum::<f32>() / homes.len() as f32
}

impl Biosphere {
    /// The living people, if the player has placed one.
    pub fn people(&self) -> Option<&Species> {
        // Rust: `find` returns the first item the closure accepts, as an Option.
        self.living().find(|s| s.people.is_some())
    }

    /// Places the player's people on the regions in `homes` (any number,
    /// on any landmasses). Returns the new species' id.
    pub fn bring_forth(&mut self, name: &str, traits: Traits, mut people: People, homes: &[usize]) -> Result<u32, PlaceError> {
        if !self.env.is_ready() {
            return Err(PlaceError::NotReady);
        }
        if homes.is_empty() {
            return Err(PlaceError::NoHomeland);
        }
        if let Some(p) = self.people() {
            return Err(PlaceError::AlreadyPresent(p.name.clone()));
        }
        // Rust: `iter().find(..)` returns Option<&usize>; `if let Some(&r)` copies the region out.
        if let Some(&r) = homes.iter().find(|&&r| r >= COUNT || self.env.capacity[r] <= 0.0) {
            return Err(PlaceError::Barren(r));
        }
        let id = self.species.len() as u32;
        // Deterministic names for the scientific part, from the seed and the year they arrive.
        let mut rng = Rng::derive(self.seed ^ 0x9E0_91E, self.year ^ id as u64);
        // Names of each distinct homeland, in the order chosen.
        let mut lands: Vec<String> = Vec::new();
        for &r in homes {
            let n = self.place_name(r);
            if !lands.contains(&n) {
                lands.push(n);
            }
        }
        people.homelands = lands.clone();
        let name = name.trim();
        let mut s = Species {
            id,
            // Rust: `if cond { a } else { b }` as an expression; both arms produce a String.
            name: if name.is_empty() { "The People".to_string() } else { name.to_string() },
            custom_name: true,
            genus: naming::genus(&mut rng, &traits),
            epithet: "sapiens".into(),
            traits,
            parent: None,
            children: Vec::new(),
            born: self.year,
            origin: lands.join(", "),
            extinct: None,
            smitten: None,
            pop: vec![0.0; COUNT],
            total: 0.0,
            range: 0,
            suit: Vec::new(),
            // Rust: Box::new puts the record on the heap, so the many species without one only pay for a pointer.
            people: Some(Box::new(people)),
            managed: false,
        };
        s.refresh_suit(&self.env);
        for &home in homes {
            settle(&self.env, &mut s, home);
        }
        // Totals now, so the panel shows a population before the next year runs.
        let (mut total, mut range) = (0.0f32, 0u32);
        for r in 0..COUNT {
            total += s.pop[r] * self.env.area[r];
            if s.pop[r] > self.env.present[r] {
                range += 1;
            }
        }
        s.total = total;
        s.range = range;
        self.species.push(s);
        let year = self.year;
        self.events.push(Event { year, kind: EventKind::Arrival { species: id, lands } });
        self.changes += 1;
        Ok(id)
    }
}

// The first bands around one homeland: the home region and its land neighbours on the same landmass.
fn settle(env: &Env, s: &mut Species, home: usize) {
    let landmass = env.landmass[home];
    let mut queue = VecDeque::from([(home, 0u32)]);
    let mut seen = HashSet::from([home]);
    while let Some((r, d)) = queue.pop_front() {
        // Start well stocked at home (they shouldn't starve on day one), thinner further out.
        let k = if d == 0 { 0.35 } else { 0.2 };
        let p = k * env.capacity[r] * s.suit[r].max(0.4);
        // Rust: f32::max keeps the larger, so overlapping homelands don't overwrite each other downward.
        s.pop[r] = s.pop[r].max(p);
        if d >= HOME_RADIUS {
            continue;
        }
        env.for_walk_links(r, |n| {
            if (landmass == NO_FEATURE || env.landmass[n] == landmass) && env.capacity[n] > 0.0 && seen.insert(n) {
                queue.push_back((n, d + 1));
            }
        });
    }
}
