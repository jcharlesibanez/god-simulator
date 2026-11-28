//! Civilisations for God Simulator.
//!
//! Engine-independent and deterministic like `worldgen` and `life`: the same
//! world, the same life and the same player actions always give the same
//! history. The local language model only names things and writes prose
//! (see [`asks`]); it never decides what happens.
//!
//! The model in brief:
//! - The player's people live on life's 128 × 64 regions as **cultures**
//!   ([`culture`]), each with its own language, values and knowledge.
//!   Groups that lose touch with their kin drift into new cultures.
//! - Each region's **food** ([`pop`]) comes from what is really there:
//!   wild plants and game from the life simulation, fish along coasts and
//!   rivers, and the crops and beasts the culture has domesticated. People
//!   grow toward what the land feeds and move on when crowded.
//! - **Technology** ([`tech`]) is techniques applied to the materials
//!   ([`materials`]) a culture can reach, to answer the needs that press on it.
//! - Where food is reliable, people **settle** ([`settle`]); villages grow
//!   into towns and cities; **polities** ([`polity`]) form around them,
//!   expand, split, unite, trade and go to war.
//! - Everything notable goes into the **chronicle** ([`chronicle`]).

pub mod asks;
pub mod chronicle;
pub mod culture;
pub mod land;
pub mod language;
pub mod materials;
pub mod polity;
pub mod pop;
pub mod progress;
pub mod render;
pub mod save;
pub mod settle;
pub mod spread;
pub mod tech;
pub mod territory;

pub use chronicle::{Entry, EntryKind};
pub use culture::{Climate, Culture};
pub use polity::{Polity, War};
pub use settle::{Kind, Settlement};
pub use tech::{Cap, Invention, Need, Technique};

use land::Land;
use life::env::COUNT;
use life::Biosphere;
use serde::{Deserialize, Serialize};
use worldgen::rng::Rng;
use worldgen::World;

/// "None" for culture, polity and settlement ids.
pub const NONE: u32 = u32::MAX;

/// Everything about the player's people's civilisations.
#[derive(Clone, Serialize, Deserialize)]
pub struct Civ {
    pub seed: u64,
    /// The people's species id in the biosphere.
    pub people: u32,
    /// Year (of life's calendar) when civilisation began, and the last year simulated.
    pub begun: u64,
    pub year: u64,
    pub cultures: Vec<Culture>,
    pub polities: Vec<Polity>,
    pub settlements: Vec<Settlement>,
    pub materials: materials::Materials,
    pub inventions: Vec<Invention>,
    pub chronicle: Vec<Entry>,
    pub next_entry: u64,
    /// Every war, past and present.
    pub wars: Vec<War>,
    /// Pairs of polities trading (smaller id first).
    pub trade: Vec<(u32, u32)>,
    /// Techniques already invented somewhere (bits, see `Technique::bit`).
    pub firsts: u64,
    /// Turning points reached: first village, first town, first city, first war.
    pub first_village: bool,
    pub first_city: bool,
    pub first_war: bool,

    // Per region:
    /// People living there.
    pub pop: Vec<f32>,
    /// The culture living there (NONE if empty).
    pub culture_of: Vec<u32>,
    /// The polity ruling it (NONE if none).
    pub owner: Vec<u32>,
    /// The settlement in it (NONE if none). One per region at most.
    pub settlement_of: Vec<u32>,
    /// Years each region has been out of touch with the heart of its culture.
    pub drift: Vec<u16>,

    /// Requests waiting for the language model.
    #[serde(default)]
    pub asks: Vec<asks::Ask>,
    /// The highest rung anyone has reached on each progress track (see [`progress`]).
    // Rust: `#[serde(default)]` lets saves from before this field load (it starts empty).
    #[serde(default)]
    pub progress: Vec<u8>,
    /// The first time anyone reached each rung, oldest first.
    #[serde(default)]
    pub milestones: Vec<progress::Milestone>,
    /// Turning-point entries the game hasn't shown yet (it pauses on them).
    #[serde(skip)]
    pub turning: Vec<u64>,

    // Rebuilt, not saved:
    #[serde(skip)]
    pub land: Land,
    /// Food per region for its culture (see `pop::Food`), refreshed every few years.
    #[serde(skip)]
    pub food: Vec<pop::Food>,
    /// Wild game per region: biomass of animals worth hunting, per unit of land.
    #[serde(skip)]
    pub game: Vec<f32>,
    /// Minerals and plants found in each region, worked out as needed.
    #[serde(skip)]
    pub rmats: Vec<Vec<u32>>,
    /// Animals living in each region (material ids), refreshed every few years.
    #[serde(skip)]
    pub fauna: Vec<Vec<u32>>,
    /// Wild plant food per unit of land, from life.
    #[serde(skip)]
    pub wild: Vec<f32>,
    /// Names of landmasses (world feature id → name), for the chronicle.
    #[serde(skip)]
    pub land_names: std::collections::BTreeMap<u32, String>,
    /// The people's nature (from their species), refreshed every year.
    // Rust: `default = "..."` names a function serde calls for the value, since Traits has no Default.
    #[serde(skip, default = "placeholder_traits")]
    pub traits: life::Traits,
    /// Bumped whenever anything changes, so the game knows when to redraw.
    #[serde(skip)]
    pub changes: u64,
    /// Bumped when region ownership changes, so the game redraws borders.
    #[serde(skip)]
    pub borders: u64,
    /// Contact between cultures (smaller id first) from the last diffusion, by strength.
    #[serde(skip)]
    pub contact: std::collections::BTreeMap<(u32, u32), f32>,
    /// Peoples whose main state fell to foreigners since the last check: (conquered, conqueror) cultures.
    #[serde(default)]
    pub conquests: Vec<(u32, u32)>,
    /// Whether this history has the rival-route techniques. Older saves load
    /// with false and are brought up to date by `prepare`.
    #[serde(default)]
    pub routes: bool,
}

fn placeholder_traits() -> life::Traits {
    life::people::suggested_traits(&Default::default(), &[])
}

/// Turns life's biomass for the people into a head count (as `Biosphere::head_count` does).
fn heads_from_biomass(pop: f32, area: f32, mass: f32) -> f32 {
    pop * area * life::species::KG_PER_UNIT as f32 / mass.max(1.0)
}

impl Civ {
    /// Begins civilisation for the living people of `life` (None if there are
    /// none). Each group of bands cut off from the others over land becomes a
    /// culture of its own; all speak languages descended from one.
    pub fn begin(world: &World, life: &mut Biosphere) -> Option<Civ> {
        let people = life.people()?.id;
        let seed = life.seed;
        let mut civ = Civ {
            seed,
            people,
            begun: life.year,
            year: life.year,
            cultures: Vec::new(),
            polities: Vec::new(),
            settlements: Vec::new(),
            materials: Default::default(),
            inventions: Vec::new(),
            chronicle: Vec::new(),
            next_entry: 0,
            wars: Vec::new(),
            trade: Vec::new(),
            firsts: 0,
            first_village: false,
            first_city: false,
            first_war: false,
            pop: vec![0.0; COUNT],
            culture_of: vec![NONE; COUNT],
            owner: vec![NONE; COUNT],
            settlement_of: vec![NONE; COUNT],
            drift: vec![0; COUNT],
            asks: Vec::new(),
            progress: Vec::new(),
            milestones: Vec::new(),
            turning: Vec::new(),
            land: Land::default(),
            food: Vec::new(),
            game: Vec::new(),
            rmats: Vec::new(),
            fauna: Vec::new(),
            wild: Vec::new(),
            traits: life.species[people as usize].traits,
            land_names: Default::default(),
            changes: 0,
            borders: 0,
            contact: Default::default(),
            conquests: Vec::new(),
            routes: true,
        };
        // Minerals are registered first, so a mineral's material id is its catalogue index.
        for k in 0..world.geology.minerals.len() {
            civ.materials.mineral(world, k as u8);
        }
        civ.prepare(world, life);
        // The people as they are now, in head counts.
        let s = &life.species[people as usize];
        let mass = s.traits.mass_kg;
        let heads: Vec<f32> = (0..COUNT)
            .map(|r| if life.present(s, r) { heads_from_biomass(s.pop[r], life.env.area[r], mass) } else { 0.0 })
            .collect();
        // Groups of occupied regions connected over land.
        let groups = culture::land_groups(&life.env, &heads);
        let proto = language::Language::new(seed ^ 0xC17_0000);
        let mut ids = Vec::new();
        for (k, group) in groups.iter().enumerate() {
            let lang = if k == 0 { proto.clone() } else { proto.mutate(seed ^ (0xC17_0001 + k as u64)) };
            // The group's most populous region is its heartland.
            // Rust: `max_by` with total_cmp picks the region with the most people.
            let home = *group.iter().max_by(|&&a, &&b| heads[a].total_cmp(&heads[b])).unwrap();
            let c = civ.new_culture(None, lang, home, &life.species[people as usize].traits);
            for &r in group {
                civ.culture_of[r] = c;
            }
            ids.push(c);
        }
        // Start each region at what its foragers can live off (but no more than were there).
        civ.refresh_food(life);
        for r in 0..COUNT {
            if civ.culture_of[r] != NONE {
                civ.pop[r] = heads[r].min(0.6 * civ.food[r].k).max(30.0);
            }
        }
        // Every culture arrives knowing a little: the best edge, fire and carving its land allows.
        civ.refresh_access_all();
        for &c in &ids {
            for t in [Technique::Knap, Technique::Kindle, Technique::Carve] {
                if let Some(cand) = civ.best_invention(c as usize, Need::Wonder, Some(t), &mut Rng::derive(seed, c as u64)) {
                    civ.adopt(c as usize, cand, false);
                }
            }
        }
        civ.refresh_food(life);
        civ.record(EntryKind::Arrival { cultures: ids.clone() }, chronicle::NOTABLE, None);
        for &c in &ids {
            civ.ask(asks::Ask::Culture(c));
        }
        civ.write_back(life);
        Some(civ)
    }

    /// Rebuilds everything not saved (after loading, or when the world changed).
    pub fn prepare(&mut self, world: &World, life: &Biosphere) {
        self.land = Land::survey(world, &life.env);
        self.land_names = world.features.iter().filter(|f| !f.kind.is_water()).map(|f| (f.id, f.name.clone())).collect();
        self.materials.reindex();
        self.rmats = vec![Vec::new(); COUNT];
        self.fauna = vec![Vec::new(); COUNT];
        self.game = vec![0.0; COUNT];
        self.wild = vec![0.0; COUNT];
        if let Some(s) = life.species.get(self.people as usize) {
            self.traits = s.traits;
        }
        self.refresh_game(life);
        // Saves from before rival routes: "By air" gained a rung (balloons) below flying machines.
        if !self.routes {
            let air = progress::Track::Air;
            if let Some(l) = self.progress.get_mut(air as usize) {
                *l = (*l * 2).min(air.top());
            }
            for m in self.milestones.iter_mut().filter(|m| m.track == air) {
                m.level = (m.level * 2).min(air.top());
            }
            self.routes = true;
        }
        // Saves from before per-culture adaptation: every culture starts from the species' climate.
        let start = culture::Climate::of(&self.traits);
        for c in self.cultures.iter_mut().filter(|c| c.climate.is_none()) {
            c.climate = Some(start);
        }
        let winged = self.traits.flight;
        // Rust: split borrows: `inventions` and `materials` are read while each culture is changed.
        let (inventions, mats) = (&self.inventions, &self.materials);
        for c in self.cultures.iter_mut() {
            c.know.recompute(inventions, mats, winged);
        }
        self.refresh_access_all();
        self.refresh_food(life);
        self.changes += 1;
        self.borders += 1;
    }

    /// Whether `prepare` has run since loading.
    pub fn is_ready(&self) -> bool {
        self.land.is_ready() && self.food.len() == COUNT
    }

    /// Whether the people still live.
    pub fn alive(&self, life: &Biosphere) -> bool {
        life.species.get(self.people as usize).is_some_and(|s| s.is_alive())
    }

    /// Whether the people have settled anywhere yet. From then on the world is
    /// theirs: the game stops terrain editing and smiting of the people.
    pub fn settled(&self) -> bool {
        self.first_village
    }

    /// Advances civilisation by one year. Call after `life.tick()`.
    pub fn tick(&mut self, world: &World, life: &mut Biosphere) {
        if !self.is_ready() {
            self.prepare(world, life);
        }
        if !self.alive(life) {
            return;
        }
        self.year = life.year;
        let y = self.year;
        let mut rng = Rng::derive(self.seed ^ 0xC1_71C, y);
        if y.is_multiple_of(5) {
            self.refresh_game(life);
            self.refresh_food(life);
        }
        if let Some(s) = life.species.get(self.people as usize) {
            self.traits = s.traits;
        }
        if y.is_multiple_of(10) {
            self.refresh_access_all();
            self.refresh_needs(life);
            self.adapt_cultures();
        }
        self.grow();
        if y.is_multiple_of(2) {
            self.migrate(life, &mut rng);
        }
        self.update_settlements(&mut rng);
        if y.is_multiple_of(5) {
            self.politics(&mut rng);
            self.diffuse(&mut rng);
        }
        self.invent(&mut rng);
        if y.is_multiple_of(20) {
            self.drift_apart(&mut rng);
            self.forget(&mut rng);
        }
        self.track_progress();
        self.write_back(life);
        self.changes += 1;
    }

    /// Mirrors the player's smite brush on the people (only before they settle;
    /// `hits` are the regions struck and the strength there, as from
    /// `Biosphere::brush_hits`).
    pub fn smite(&mut self, hits: &[(usize, f32)], strength: f32) {
        if self.settled() {
            return;
        }
        for &(r, frac) in hits {
            if self.pop[r] > 0.0 {
                self.pop[r] *= (1.0 - strength * frac).max(0.0);
                if self.pop[r] < 5.0 {
                    self.pop[r] = 0.0;
                    self.culture_of[r] = NONE;
                }
            }
        }
        self.changes += 1;
    }

    /// World cells per region side.
    pub fn land_cell(&self) -> usize {
        self.land.cell.max(1)
    }

    /// Total population.
    pub fn total_pop(&self) -> f64 {
        self.pop.iter().map(|&p| p as f64).sum()
    }

    /// The polity ruling a settlement's region, if any.
    pub fn owner_of_settlement(&self, sid: u32) -> Option<u32> {
        let s = self.settlements.get(sid as usize)?;
        let o = self.owner[s.region as usize];
        (o != NONE).then_some(o)
    }

    /// Renames a culture, polity, settlement or invention (blank names are ignored).
    pub fn rename(&mut self, what: Named, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        // Rust: each arm gets a mutable reference to the right record (if the id exists) and sets two fields.
        match what {
            Named::Culture(id) => {
                if let Some(c) = self.cultures.get_mut(id as usize) {
                    c.name = name.to_string();
                    c.custom_name = true;
                }
            }
            Named::Polity(id) => {
                if let Some(p) = self.polities.get_mut(id as usize) {
                    p.name = name.to_string();
                    p.custom_name = true;
                }
            }
            Named::Settlement(id) => {
                if let Some(s) = self.settlements.get_mut(id as usize) {
                    s.name = name.to_string();
                    s.custom_name = true;
                }
            }
            Named::Invention(id) => {
                if let Some(i) = self.inventions.get_mut(id as usize) {
                    i.name = name.to_string();
                    i.custom_name = true;
                }
            }
        }
        self.changes += 1;
        self.borders += 1;
    }

    /// The living cultures.
    pub fn living_cultures(&self) -> impl Iterator<Item = &Culture> + '_ {
        self.cultures.iter().filter(|c| c.vanished.is_none())
    }

    /// The polities that still exist.
    pub fn living_polities(&self) -> impl Iterator<Item = &Polity> + '_ {
        self.polities.iter().filter(|p| p.fell.is_none())
    }

    /// Whether two polities are at war now.
    pub fn at_war(&self, a: u32, b: u32) -> bool {
        self.wars.iter().any(|w| w.ended.is_none() && ((w.a == a && w.b == b) || (w.a == b && w.b == a)))
    }

    /// Whether two polities trade.
    pub fn trading(&self, a: u32, b: u32) -> bool {
        let key = (a.min(b), a.max(b));
        self.trade.contains(&key)
    }

    /// Takes the turning points the game hasn't shown yet.
    pub fn take_turning(&mut self) -> Vec<u64> {
        // Rust: std::mem::take swaps in an empty Vec and returns the old one.
        std::mem::take(&mut self.turning)
    }
}

/// Something the player can rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Culture(u32),
    Polity(u32),
    Settlement(u32),
    Invention(u32),
}

#[cfg(test)]
mod tests;
