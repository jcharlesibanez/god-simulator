//! Materials: everything a people can make things from or live off. Every
//! material is a bundle of physical properties ([`Props`]) and nothing else.
//! There are three sources:
//!
//! - **Minerals** from the world's geology (rocks, clays, ores, fuels, salts…).
//! - **Plants**: each landmass grows its own wood, fibre plant, staple food
//!   plant and herb for each kind of plant cover. A continent's grasslands
//!   may hold a grain that domesticates easily, while another continent's
//!   grasslands hold nothing worth sowing.
//! - **Animals**: the living species of the life simulation. Their hides,
//!   bone and meat, and whether they can be tamed, follow from their evolved
//!   traits (size, temperament, sociality, climate).
//!
//! The registry hands out ids in the order materials are first met, which
//! is deterministic because the whole simulation is.

use crate::land::Flora;
use life::{Biosphere, Species};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use worldgen::geology::{Props, Setting};
use worldgen::rng::Rng;
use worldgen::World;

/// The kinds of plant material each plant cover provides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlantKind {
    Wood,
    Fibre,
    Staple,
    Herb,
}

/// Where a material comes from.
// Rust: deriving Hash + Eq lets Source be a HashMap key, which the registry uses to find a material by origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// Index into the world's geology catalogue.
    Mineral(u8),
    /// A plant of one landmass (a world feature id) and plant cover.
    Plant { landmass: u32, flora: Flora, kind: PlantKind },
    /// A species of the biosphere.
    Animal(u32),
}

/// A material.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Material {
    pub id: u32,
    pub source: Source,
    pub props: Props,
    pub color: [u8; 3],
    /// For living things: the climate they thrive in (°C, tolerance, moisture 0–1).
    pub climate: Option<(f32, f32, f32)>,
    /// A plain description from its properties, e.g. "a hard, brittle stone that breaks to keen edges".
    pub what: String,
}

impl Material {
    /// How well a living material (crop or herd animal) does in a climate, 0–1.
    /// Kept animals and sown plants are looked after, so they tolerate more than in the wild.
    pub fn climate_fit(&self, temp: f32, moist: f32) -> f32 {
        // Rust: `let Some(..) = .. else { return .. }` unpacks the Option or bails out.
        let Some((t0, tol, m0)) = self.climate else { return 1.0 };
        let dt = (temp - t0) / (tol * 1.6).max(3.0);
        let dm = (moist - m0) / 0.35;
        (-0.5 * (dt * dt + dm * dm)).exp()
    }

    pub fn is_living(&self) -> bool {
        // Rust: `matches!` with `|` checks for either variant.
        matches!(self.source, Source::Plant { .. } | Source::Animal(_))
    }
}

/// All materials met so far.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Materials {
    pub list: Vec<Material>,
    /// Lookup from source to id; rebuilt after loading.
    #[serde(skip)]
    index: HashMap<Source, u32>,
}

impl Materials {
    /// Rebuilds the lookup table (after loading a save).
    pub fn reindex(&mut self) {
        self.index = self.list.iter().map(|m| (m.source, m.id)).collect();
    }

    pub fn get(&self, id: u32) -> &Material {
        &self.list[id as usize]
    }

    /// The id of a mineral, registering it on first sight.
    pub fn mineral(&mut self, world: &World, k: u8) -> Option<u32> {
        let src = Source::Mineral(k);
        // Rust: `if let Some(&id) = map.get(..)` copies the id out of the map when present.
        if let Some(&id) = self.index.get(&src) {
            return Some(id);
        }
        let m = world.geology.minerals.get(k as usize)?;
        let what = describe(&m.props, Some(m.setting), None);
        Some(self.add(src, m.props, m.color, None, what))
    }

    /// The id of a plant of `landmass` and `flora`, registering it on first sight.
    /// `climate` is the climate where it was first met (°C, moisture).
    pub fn plant(&mut self, seed: u64, landmass: u32, flora: Flora, kind: PlantKind, climate: (f32, f32)) -> Option<u32> {
        if kind == PlantKind::Wood && !flora.wooded() {
            return None;
        }
        let src = Source::Plant { landmass, flora, kind };
        if let Some(&id) = self.index.get(&src) {
            return Some(id);
        }
        let (props, color) = plant_props(seed, landmass, flora, kind);
        let what = describe(&props, None, Some(kind_word(kind, flora)));
        let tol = match flora {
            Flora::TropicalForest | Flora::Savanna => 5.0,
            Flora::Desert | Flora::Tundra => 6.0,
            _ => 7.0,
        };
        Some(self.add(src, props, color, Some((climate.0, tol, climate.1)), what))
    }

    /// The id of an animal species, registering it on first sight.
    pub fn animal(&mut self, s: &Species) -> u32 {
        let src = Source::Animal(s.id);
        if let Some(&id) = self.index.get(&src) {
            return id;
        }
        let (props, noun) = animal_props(s);
        let t = &s.traits;
        let what = describe(&props, None, Some(noun));
        self.add(src, props, t.color, Some((t.temp_opt, t.temp_tol, t.moist_opt)), what)
    }

    fn add(&mut self, source: Source, props: Props, color: [u8; 3], climate: Option<(f32, f32, f32)>, what: String) -> u32 {
        let id = self.list.len() as u32;
        self.list.push(Material { id, source, props, color, climate, what });
        self.index.insert(source, id);
        id
    }
}

// A stable random stream for one plant, from the world seed and the plant's identity.
fn plant_rng(seed: u64, landmass: u32, flora: Flora, kind: PlantKind) -> Rng {
    let k = (landmass as u64) << 16 | (flora as u64) << 4 | kind as u64;
    Rng::derive(seed ^ 0x9A4_7E5, k)
}

// The properties of one landmass's plant of a given kind and cover.
fn plant_props(seed: u64, landmass: u32, flora: Flora, kind: PlantKind) -> (Props, [u8; 3]) {
    let mut rng = plant_rng(seed, landmass, flora, kind);
    // Rust: a closure capturing `rng` mutably; each call draws the next number.
    let mut r = |lo: f32, hi: f32| rng.range(lo as f64, hi as f64) as f32;
    match kind {
        PlantKind::Wood => {
            // Tropical woods range from very dense to light enough to float; boreal woods are soft, light and resinous.
            let (density, hard, fuel) = match flora {
                Flora::TropicalForest => (r(0.25, 1.15), r(0.2, 0.7), r(0.4, 0.7)),
                Flora::BorealForest => (r(0.35, 0.6), r(0.15, 0.35), r(0.6, 0.85)),
                Flora::Savanna | Flora::Scrub => (r(0.6, 1.0), r(0.3, 0.6), r(0.5, 0.8)),
                _ => (r(0.5, 0.9), r(0.3, 0.6), r(0.45, 0.7)),
            };
            let p = Props {
                hardness: hard,
                toughness: r(0.4, 0.9),
                flexibility: r(0.2, 0.85),
                density,
                workability: r(0.4, 0.85),
                fuel,
                fibre: r(0.05, 0.35),
                potency: r(0.0, 0.3),
                pigment: r(0.0, 0.3),
                melting: 300.0,
                ..Default::default()
            };
            let col = [(110.0 + r(-30.0, 40.0)) as u8, (80.0 + r(-25.0, 30.0)) as u8, (50.0 + r(-20.0, 20.0)) as u8];
            (p, col)
        }
        PlantKind::Fibre => {
            let p = Props {
                fibre: r(0.35, 0.95),
                flexibility: r(0.3, 0.8),
                toughness: r(0.2, 0.6),
                density: r(0.15, 0.7),
                workability: r(0.6, 0.95),
                nutrition: r(0.0, 0.2),
                tame: r(0.1, 0.8),
                insulation: r(0.0, 0.4),
                fuel: r(0.2, 0.5),
                melting: 250.0,
                ..Default::default()
            };
            (p, [(150.0 + r(-30.0, 50.0)) as u8, (150.0 + r(-30.0, 40.0)) as u8, (90.0 + r(-30.0, 30.0)) as u8])
        }
        PlantKind::Staple => {
            // Some covers are generous: grasslands, savannas and woodlands often hold good food plants; tundra rarely.
            let (n_lo, n_hi, t_lo, t_hi) = match flora {
                Flora::Grassland | Flora::Savanna => (0.45, 0.95, 0.2, 0.95),
                Flora::TemperateForest | Flora::TropicalForest | Flora::Scrub => (0.35, 0.9, 0.1, 0.85),
                Flora::Desert => (0.25, 0.65, 0.05, 0.6),
                Flora::BorealForest | Flora::Tundra => (0.1, 0.45, 0.0, 0.35),
            };
            let p = Props {
                nutrition: r(n_lo, n_hi),
                tame: r(t_lo, t_hi),
                potency: r(0.0, 0.3),
                fuel: r(0.0, 0.3),
                fibre: r(0.0, 0.3),
                density: r(0.4, 1.2),
                workability: r(0.5, 0.9),
                melting: 200.0,
                ..Default::default()
            };
            (p, [(200.0 + r(-40.0, 40.0)) as u8, (170.0 + r(-50.0, 40.0)) as u8, (70.0 + r(-40.0, 60.0)) as u8])
        }
        PlantKind::Herb => {
            let p = Props {
                potency: r(0.3, 0.95),
                pigment: r(0.0, 0.9),
                nutrition: r(0.0, 0.3),
                tame: r(0.0, 0.6),
                fibre: r(0.0, 0.3),
                workability: r(0.6, 1.0),
                density: r(0.3, 0.9),
                melting: 200.0,
                ..Default::default()
            };
            (p, [(90.0 + r(-40.0, 120.0)) as u8, (120.0 + r(-40.0, 60.0)) as u8, (80.0 + r(-40.0, 120.0)) as u8])
        }
    }
}

// What an animal offers, from its traits: meat, hide, bone, wool and whether it can be tamed.
// Rust: returns a tuple of the properties and a noun for descriptions (a &'static str literal).
fn animal_props(s: &Species) -> (Props, &'static str) {
    let t = &s.traits;
    let lm = (t.mass_kg.max(0.01)).log10(); // -2 (10 g) … 4 (10 t)
    let herbivore = t.carnivory < 0.3;
    // Docile, herd-living plant-eaters tame best; solitary, fierce or meat-eating ones hardly at all.
    let size_ok = if t.flight { 0.8 } else { (1.0 - ((lm - 2.0) / 2.2).powi(2)).clamp(0.1, 1.0) };
    let diet_ok = if herbivore { 1.0 } else if t.carnivory < 0.7 { 0.7 } else { 0.45 };
    let tame = ((1.0 - t.temperament) * (0.25 + 0.75 * t.sociality) * size_ok * diet_ok).clamp(0.0, 1.0);
    // Cold-adapted animals have warm coats; social cold-country grazers have wool.
    let cold = ((12.0 - t.temp_opt) / 25.0).clamp(0.0, 1.0);
    let p = Props {
        nutrition: (0.25 + 0.15 * lm).clamp(0.05, 0.9),
        tame,
        strength: if t.flight { 0.0 } else { ((lm - 1.5) / 2.0).clamp(0.0, 1.0) },
        toughness: (0.25 + 0.15 * lm).clamp(0.1, 0.9),
        insulation: (cold * if t.flight { 0.9 } else { 0.8 }).clamp(0.0, 1.0),
        fibre: (cold * t.sociality * if herbivore { 0.9 } else { 0.4 } + 0.2).clamp(0.0, 1.0),
        hardness: (0.25 + 0.06 * lm).clamp(0.1, 0.5),
        flexibility: (0.2 + 0.1 * lm).clamp(0.1, 0.6),
        workability: 0.55,
        // Fliers are light for their size (hollow bones): that's how messenger birds are told apart.
        density: if t.flight { 0.6 } else { 1.0 },
        lustre: if t.flight { 0.4 } else if t.mass_kg > 1500.0 { 0.6 } else { 0.1 },
        potency: 0.05,
        melting: 200.0,
        ..Default::default()
    };
    // Rust: a match on (bool, Diet) picks a noun for the plain description.
    let noun = match (t.flight, t.diet()) {
        (true, _) => "bird",
        (false, life::Diet::Herbivore) if t.mass_kg > 100.0 => "large grazing beast",
        (false, life::Diet::Herbivore) => "small plant-eater",
        (false, life::Diet::Omnivore) => "forager beast",
        (false, life::Diet::Carnivore) => "hunting beast",
    };
    (p, noun)
}

fn kind_word(kind: PlantKind, flora: Flora) -> &'static str {
    match (kind, flora) {
        (PlantKind::Wood, Flora::BorealForest) => "conifer wood",
        (PlantKind::Wood, Flora::Scrub | Flora::Savanna) => "wood of scattered trees",
        (PlantKind::Wood, _) => "wood",
        (PlantKind::Fibre, Flora::Grassland | Flora::Savanna | Flora::Tundra) => "tough grass or reed",
        (PlantKind::Fibre, _) => "fibrous plant",
        (PlantKind::Staple, Flora::Grassland | Flora::Savanna) => "seed-bearing grass",
        (PlantKind::Staple, Flora::Desert) => "hardy desert food plant",
        (PlantKind::Staple, _) => "root or fruit plant",
        (PlantKind::Herb, _) => "herb",
    }
}

/// A plain-words description of a material from its properties, for
/// fallback text and for the language model's prompts. `setting` is where a
/// mineral is found; `noun` is what a living thing is ("wood", "bird").
pub fn describe(p: &Props, setting: Option<Setting>, noun: Option<&str>) -> String {
    let mut words: Vec<&str> = Vec::new();
    // Rust: a closure that pushes a word when a condition holds; it borrows `words` mutably while it lives.
    let mut add = |cond: bool, w: &'static str| {
        if cond {
            words.push(w);
        }
    };
    add(p.hardness > 0.7, "very hard");
    add(p.hardness > 0.45 && p.hardness <= 0.7 && noun.is_none(), "hard");
    add(p.hardness < 0.25 && noun.is_none() && p.plasticity < 0.5, "soft");
    add(p.sharpness > 0.55, "breaking to keen edges");
    add(p.toughness < 0.25 && noun.is_none(), "brittle");
    add(p.toughness > 0.75, "tough");
    add(p.plasticity > 0.5, "shapeable when wet");
    add(p.fuel > 0.55, "burning hot");
    add(p.binder > 0.4, "burning to a binding lime");
    add(p.preservative > 0.55, "keeping food from spoiling");
    add(p.transparency > 0.6, "clear");
    add(p.density < 1.0 && p.density > 0.0, "light enough to float");
    add(p.density > 9.0, "very heavy");
    add(p.fibre > 0.55, "long-fibred");
    add(p.flexibility > 0.65, "springy");
    add(p.insulation > 0.5, "warm-coated");
    add(p.nutrition > 0.6, "nourishing");
    add(p.tame > 0.55, "easily tamed");
    add(p.strength > 0.55, "strong");
    add(p.potency > 0.6, "potent");
    add(p.pigment > 0.6, "richly coloured");
    add(p.lustre > 0.75, "shining");
    add(p.workability > 0.75 && p.plasticity < 0.5, "easily worked");
    let base = if let Some(n) = noun {
        n.to_string()
    } else if p.reducible >= 0.95 {
        format!("pure metal, melting at about {:.0} °C", round_to(p.melting, 50.0))
    } else if p.reducible > 0.0 {
        format!("rock holding a metal that melts at about {:.0} °C", round_to(p.melting, 50.0))
    } else if p.plasticity > 0.5 {
        "clay".to_string()
    } else if p.fuel > 0.5 {
        "black mineral".to_string()
    } else if p.preservative > 0.5 {
        "salty crust".to_string()
    } else if p.pigment > 0.55 {
        "coloured earth".to_string()
    } else {
        "stone".to_string()
    };
    let mut s = String::from("a ");
    if !words.is_empty() {
        // Rust: `join(", ")` glues the words of a Vec<&str> together with a separator.
        s.push_str(&words.join(", "));
        s.push(' ');
    }
    s.push_str(&base);
    if let Some(st) = setting {
        s.push_str(" found in ");
        s.push_str(st.phrase());
    }
    s
}

fn round_to(v: f32, step: f32) -> f32 {
    (v / step).round() * step
}

/// The animal materials for the species living in region `r` (the most
/// abundant few, ignoring the people themselves), registering any new ones.
pub fn fauna_at(mats: &mut Materials, life: &Biosphere, people: u32, r: usize) -> Vec<u32> {
    life.top_at(r, 6)
        .into_iter()
        .filter(|&(id, _)| id != people && life.species[id as usize].traits.mass_kg >= 0.3)
        .take(4)
        .map(|(id, _)| mats.animal(&life.species[id as usize]))
        .collect()
}
