//! Species: heritable traits, how well they fit a region, and their names.

use crate::env::{self, Env};
use serde::{Deserialize, Serialize};
// Rust: RangeInclusive is the type of `a..=b`; it's returned by `prey_bins` below.
use std::ops::RangeInclusive;

/// Number of body-mass classes used for predation (prey are grouped by size).
pub const MASS_BINS: usize = 8;

/// Heritable traits. Everything a species does (what it eats, where it can
/// live, how fast it breeds and spreads) follows from these numbers, and
/// they drift as species evolve.
// Rust: Copy is allowed because every field is plain data (numbers, a bool and a byte array), so traits are copied on assignment with no .clone() needed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traits {
    /// Typical adult body mass in kg (0.01 to ~10 000).
    pub mass_kg: f32,
    /// Share of the diet that is meat: 0 = plants only, 1 = meat only.
    pub carnivory: f32,
    /// Preferred temperature (°C) and how far from it the species copes.
    pub temp_opt: f32,
    pub temp_tol: f32,
    /// Preferred moisture (0–1) and tolerance.
    pub moist_opt: f32,
    pub moist_tol: f32,
    /// 0 = open-country animal, 1 = forest dweller.
    pub forest: f32,
    /// Fliers cross water gaps; walkers can't.
    pub flight: bool,
    /// 0 = solitary, 1 = lives in big herds or flocks.
    pub sociality: f32,
    /// 0 = docile, 1 = aggressive. (Later, a hint at how tameable it is.)
    pub temperament: f32,
    /// Coat or plumage colour, used for map icons and range overlays.
    pub color: [u8; 3],
}

/// Diet category, from `carnivory`.
// Rust: deriving Hash and Eq lets Diet be used as a HashMap key; PartialOrd/Ord let a list of them be sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Diet {
    Herbivore,
    Omnivore,
    Carnivore,
}

impl Diet {
    pub fn label(self) -> &'static str {
        match self {
            Diet::Herbivore => "Herbivore",
            Diet::Omnivore => "Omnivore",
            Diet::Carnivore => "Carnivore",
        }
    }
}

impl Traits {
    pub fn diet(&self) -> Diet {
        // Rust: an if/else chain is an expression too; the chosen branch's value is returned.
        if self.carnivory < 0.3 {
            Diet::Herbivore
        } else if self.carnivory < 0.7 {
            Diet::Omnivore
        } else {
            Diet::Carnivore
        }
    }

    /// "Tiny", "Small", ..., for descriptions.
    pub fn size_label(&self) -> &'static str {
        // Rust: a match on a float with guards (`m if m < 1.0`); floats can't be matched against ranges of literal patterns as neatly, so guards are used.
        match self.mass_kg {
            m if m < 1.0 => "Tiny",
            m if m < 10.0 => "Small",
            m if m < 100.0 => "Medium-sized",
            m if m < 1000.0 => "Large",
            _ => "Huge",
        }
    }

    /// How well the species fits region `r`, 0–1: climate match times habitat match.
    #[inline]
    pub fn suitability(&self, env: &Env, r: usize) -> f32 {
        // No land, no home (fliers still have to nest somewhere).
        if env.land[r] <= 0.0 {
            return 0.0;
        }
        // Distance from the preferred climate, in units of tolerance.
        let dt = (env.temp[r] - self.temp_opt) / self.temp_tol;
        let dm = (env.moist[r] - self.moist_opt) / self.moist_tol;
        // Bell curve: 1 at the optimum, ~0.6 one tolerance away, ~0.14 at two.
        let climate = (-0.5 * (dt * dt + dm * dm)).exp();
        // Forest dwellers do poorly in open country and vice versa (fliers care less).
        let k = if self.flight { 0.25 } else { 0.5 };
        let habitat = 1.0 - k * (env.cover[r] - self.forest).abs();
        climate * habitat
    }

    /// Food needed per unit of biomass per year. Small animals burn energy
    /// faster per kilogram (Kleiber's law: metabolism ∝ mass^¾, so per kg ∝ mass^-¼).
    #[inline]
    pub fn metabolism(&self) -> f32 {
        (0.5 * self.mass_kg.powf(-0.25)).clamp(0.08, 2.0)
    }

    /// Fastest possible yearly growth. Small animals breed faster.
    #[inline]
    pub fn growth_rate(&self) -> f32 {
        (0.6 * self.mass_kg.powf(-0.12)).clamp(0.12, 1.1)
    }

    /// Fraction of a region's population that wanders off each year.
    #[inline]
    pub fn dispersal(&self) -> f32 {
        if self.flight {
            0.3
        } else {
            // Bigger walkers roam further.
            (0.05 + 0.03 * (self.mass_kg + 1.0).log10()).clamp(0.04, 0.2)
        }
    }

    /// How exposed to predators the species is (fliers escape more easily).
    #[inline]
    pub fn vulnerability(&self) -> f32 {
        if self.flight { 0.5 } else { 1.0 }
    }

    /// Body-mass class: 0 = under 0.1 kg, 1 = 0.1–1 kg, 2 = 1–10 kg, ... 7 = over 100 t.
    #[inline]
    pub fn mass_bin(&self) -> usize {
        mass_bin(self.mass_kg.log10())
    }

    /// The mass classes this species hunts: prey from about 1/50 of its own
    /// mass up to about 1.5 times it.
    pub fn prey_bins(&self) -> RangeInclusive<usize> {
        let l = self.mass_kg.log10();
        mass_bin(l - 1.7)..=mass_bin(l + 0.18)
    }
}

// Mass class from log10(mass): bin 0 starts below 0.1 kg (log10 = -1).
fn mass_bin(log10_mass: f32) -> usize {
    // Rust: `as usize` on a negative float saturates to 0, but clamping first makes the intent clear.
    (log10_mass + 2.0).floor().clamp(0.0, (MASS_BINS - 1) as f32) as usize
}

/// Why a species died out.
// Rust: Serialize/Deserialize (from the serde crate) let the enum be written into save files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Extinction {
    /// Outcompeted, starved, eaten, or its habitat vanished.
    Natural,
    /// Struck down by the player.
    Smitten,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Species {
    /// Index into `Biosphere::species`; never reused, even after extinction.
    pub id: u32,
    /// Common name, e.g. "Woolly grazer". The player can rename it.
    pub name: String,
    pub custom_name: bool,
    /// Scientific name parts, e.g. "Velmarus" + "korai". Relatives share a genus.
    pub genus: String,
    pub epithet: String,
    pub traits: Traits,
    /// The species it split from (None for the founders of a new world).
    pub parent: Option<u32>,
    /// Species that later split from this one.
    pub children: Vec<u32>,
    /// Year it appeared.
    pub born: u64,
    /// Where it first appeared (a continent or island name).
    pub origin: String,
    /// Year and cause of extinction, if it's gone.
    pub extinct: Option<(u64, Extinction)>,
    /// Last year the player smote it (to attribute an extinction soon after).
    // Rust: #[serde(default)] lets older saves without this field still load (the field gets its Default value, here None).
    #[serde(default)]
    pub smitten: Option<u64>,
    /// Biomass density per region (empty once extinct).
    pub pop: Vec<f32>,
    /// Area-weighted total biomass, updated every year.
    pub total: f32,
    /// Number of regions where it is present, updated every year.
    pub range: u32,
    /// Cached `traits.suitability` for every region. Rebuilt, not saved.
    // Rust: #[serde(skip)] leaves the field out of save files; it comes back as Default (an empty Vec) when loading.
    #[serde(skip)]
    pub suit: Vec<f32>,
    /// The player's drawing and portrait, for their intelligent species only
    /// (see [`crate::people`]). Saves from before Milestone 3 load with None.
    // Rust: Option<Box<T>> is None (one pointer-sized word) for every ordinary species; Box keeps the big record off the Species itself.
    #[serde(default)]
    pub people: Option<Box<crate::people::People>>,
    /// Population set from outside each year (by the civilisation simulation)
    /// instead of by ecology. The species still eats, hunts and is hunted.
    #[serde(default)]
    pub managed: bool,
}

impl Species {
    pub fn is_alive(&self) -> bool {
        self.extinct.is_none()
    }

    /// Whether this is the player's intelligent species.
    pub fn is_people(&self) -> bool {
        self.people.is_some()
    }

    /// "Genus epithet".
    pub fn scientific(&self) -> String {
        format!("{} {}", self.genus, self.epithet)
    }

    /// Recomputes the cached suitability map from the current traits and environment.
    pub fn refresh_suit(&mut self, env: &Env) {
        // Rust: `(0..n).map(...).collect()` builds a new Vec by running the closure for every index.
        self.suit = (0..env::COUNT).map(|r| self.traits.suitability(env, r)).collect();
    }

    /// Region with the most of this species, if any are left.
    pub fn densest_region(&self) -> Option<usize> {
        // Rust: enumerate() pairs each item with its index; max_by compares with a custom function because f32 isn't totally ordered (NaN), so total_cmp gives it an order.
        self.pop
            .iter()
            .enumerate()
            .filter(|(_, p)| **p > 0.0)
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(r, _)| r)
    }
}

/// Converts biomass units to kilograms for one equatorial region.
/// Chosen so a 100 kg animal at a typical density comes out near one per km².
pub const KG_PER_UNIT: f64 = 3.0e8;
/// Area of one equatorial region in km² (Earth's circumference / RW, squared).
pub const REGION_KM2: f64 = (40_075.0 / env::RW as f64) * (40_075.0 / env::RW as f64);
