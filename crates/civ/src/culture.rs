//! Cultures: peoples with their own language, values and knowledge.
//!
//! - **Needs**: every few years each culture takes stock of what presses on
//!   it: hunger when its land is full, cold where it has spread into cold
//!   country, war after fighting, order once its polities grow large…
//! - **Invention**: now and then (more often the more people there are,
//!   the more they trade and the better they keep records) a culture tries
//!   to answer a need with a technique it can attempt and materials it can
//!   reach. The best answers are the likeliest.
//! - **Diffusion**: neighbours and trading partners learn each other's
//!   inventions, choosily, and often rebuild them from their own materials
//!   (see [`crate::spread`], which also covers forgetting).
//! - **Drift**: regions that lose touch with the heart of their culture
//!   (across the sea, or simply very far away) slowly grow apart, and in the
//!   end become a culture of their own with a daughter language.
//! - **Adaptation**: each culture's bodies slowly suit the climate where its
//!   people live (see [`Climate`]), so a people's cultures can come apart in
//!   body as well as in ways: one at home in the tropics, another in the cold.

use crate::asks::Ask;
use crate::chronicle::{EntryKind, MINOR, NOTABLE, TURNING};
use crate::language::{self, Language};
use crate::materials::{PlantKind, Source};
use crate::tech::{Cap, Ctx, Invention, Know, NEEDS, Need, Technique};
use crate::{Civ, NONE};
use life::env::{COUNT, Env};
use life::Traits;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use worldgen::rng::Rng;
use worldgen::NO_FEATURE;

/// What a culture calls a material.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MatName {
    pub name: String,
    /// How they describe it (from the language model; empty until then).
    pub what: String,
    pub llm: bool,
}

/// The climate a culture's bodies are suited to. It starts as the species'
/// own, is inherited by daughter cultures, and drifts toward where the
/// culture's people actually live. (The species' tolerances, size and diet
/// stay shared: only the preferred climate moves.)
// Rust: `Copy` makes it a plain value, copied on assignment like a number.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Climate {
    /// Preferred mean temperature (°C).
    pub temp_opt: f32,
    /// Preferred moisture (0–1).
    pub moist_opt: f32,
    /// Preferred tree cover (0 open country – 1 deep forest).
    pub forest: f32,
}

impl Climate {
    pub fn of(t: &Traits) -> Climate {
        Climate { temp_opt: t.temp_opt, moist_opt: t.moist_opt, forest: t.forest }
    }
}

/// Share of the way a culture's climate moves toward where its people live,
/// at each 10-yearly update: about 200 years to adapt most of the way.
const ADAPT_RATE: f32 = 0.05;

/// A people with its own language, ways and knowledge.
#[derive(Clone, Serialize, Deserialize)]
pub struct Culture {
    pub id: u32,
    pub name: String,
    pub custom_name: bool,
    pub llm: bool,
    /// What the name means (from the language model).
    #[serde(default)]
    pub meaning: String,
    /// The culture it grew out of.
    pub parent: Option<u32>,
    pub born: u64,
    pub vanished: Option<u64>,
    pub language: Language,
    /// Ways, each 0–1: readiness to move on, sticking together, quickness to fight, curiosity.
    pub mobility: f32,
    pub cohesion: f32,
    pub aggression: f32,
    pub curiosity: f32,
    pub know: Know,
    /// The climate their bodies suit. `None` only in saves from before
    /// per-culture adaptation; `Civ::prepare` fills it from the species.
    // Rust: `#[serde(default)]` loads a missing field as `None`.
    #[serde(default)]
    pub climate: Option<Climate>,
    /// Their names for the materials they use, by material id.
    // Rust: BTreeMap keeps its keys sorted, so it iterates (and saves) in a fixed order.
    pub names: BTreeMap<u32, MatName>,
    pub color: [u8; 3],
    /// The region where it began.
    pub home: u32,
    /// Landmasses (world feature ids) it has reached.
    pub lands: Vec<u32>,
    /// Last year it fought a war.
    pub war_year: Option<u64>,
    /// The most people they have had lately (it decays slowly). Falling far
    /// below it is a collapse, in which crafts can be lost (see `spread`).
    #[serde(default)]
    pub peak_pop: f64,
    /// Statistics, refreshed every few years.
    pub pop: f64,
    pub regions: u32,
    #[serde(skip)]
    pub access: Vec<u32>,
    #[serde(skip)]
    pub needs: [f32; NEEDS],
    #[serde(skip)]
    pub rivers: bool,
    /// Shares of their people in cold country, rugged hills and on coasts (refreshed with the needs).
    #[serde(skip)]
    pub terrain: [f32; 3],
}

impl Culture {
    /// How readily they take up technique `t`, 0–1, given rival routes they
    /// are already invested in (see [`Technique::rivals`]). 1 means freely.
    /// Curious peoples barely hold back (about 1.5× slower for a matching
    /// investment); traditional ones hold back hard (about 10× slower).
    pub fn lock_in(&self, t: Technique) -> f32 {
        // Investment: the rivals they know, weighted by how hard each was to reach, relative to `t`.
        let invest: f32 = t.rivals().iter().filter(|&&r| self.know.knows(r)).map(|r| 1.0 + r.tier() as f32).sum::<f32>() / (1.0 + t.tier() as f32);
        if invest <= 0.0 {
            return 1.0;
        }
        let strength = 0.5 + 8.5 * (1.0 - self.curiosity).powi(2);
        1.0 / (1.0 + strength * invest.min(2.0))
    }

    /// The climate their bodies suit (see [`Climate`]).
    pub fn climate(&self) -> Climate {
        // Only a save from before per-culture adaptation lacks one, and `Civ::prepare` fills
        // those in before anything reads them; this fallback is the people's default.
        self.climate.unwrap_or(Climate { temp_opt: 18.0, moist_opt: 0.5, forest: 0.5 })
    }
}

/// What a culture might invent: a technique, its materials, and how good it would be.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub technique: Technique,
    pub materials: Vec<u32>,
    pub quality: f32,
    pub effects: Vec<(Cap, f32)>,
    pub need: Need,
    pub gain: f32,
}

/// Groups of regions with people (`heads[r] > 0`) connected over land.
pub fn land_groups(env: &Env, heads: &[f32]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; COUNT];
    let mut groups = Vec::new();
    for start in 0..COUNT {
        if heads[start] <= 0.0 || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut q = VecDeque::from([start]);
        let mut group = Vec::new();
        while let Some(r) = q.pop_front() {
            group.push(r);
            env.for_walk_links(r, |n| {
                if heads[n] > 0.0 && !seen[n] {
                    seen[n] = true;
                    q.push_back(n);
                }
            });
        }
        groups.push(group);
    }
    // Biggest group first, so the first culture is the main one.
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    groups
}

// A soft, distinct colour for a culture (used by the culture overlay).
fn culture_color(rng: &mut Rng) -> [u8; 3] {
    let h = rng.f64() as f32 * 6.0;
    // Rust: `as i32` truncates toward zero; the sector picks which channel leads.
    let x = 1.0 - ((h % 2.0) - 1.0).abs();
    let (r, g, b) = match h as i32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    // Rust: a closure converting one channel to a muted byte.
    let f = |v: f32| (70.0 + 150.0 * v) as u8;
    [f(r), f(g), f(b)]
}

impl Civ {
    /// Adds a culture and returns its id.
    pub(crate) fn new_culture(&mut self, parent: Option<u32>, language: Language, home: usize, traits: &Traits) -> u32 {
        let id = self.cultures.len() as u32;
        let mut rng = Rng::derive(self.seed ^ 0xC0_17, id as u64 * 7919 + self.year);
        // Ways come from the people's nature, varied per culture (or inherited, varied a little).
        let (mobility, cohesion, aggression, curiosity) = match parent.and_then(|p| self.cultures.get(p as usize)) {
            Some(p) => (
                (p.mobility + rng.range(-0.12, 0.12) as f32).clamp(0.05, 0.95),
                (p.cohesion + rng.range(-0.12, 0.12) as f32).clamp(0.05, 0.95),
                (p.aggression + rng.range(-0.12, 0.12) as f32).clamp(0.05, 0.95),
                (p.curiosity + rng.range(-0.12, 0.12) as f32).clamp(0.05, 0.95),
            ),
            None => (
                (0.45 + 0.3 * (1.0 - traits.sociality) + rng.range(-0.2, 0.2) as f32).clamp(0.05, 0.95),
                (0.3 + 0.5 * traits.sociality + rng.range(-0.15, 0.15) as f32).clamp(0.05, 0.95),
                (0.15 + 0.6 * traits.temperament + rng.range(-0.15, 0.15) as f32).clamp(0.05, 0.95),
                (0.5 + rng.range(-0.25, 0.25) as f32).clamp(0.05, 0.95),
            ),
        };
        let name = language.folk(&mut rng);
        // A daughter culture keeps what its parent knew and called things, and its bodies.
        let (know, names, climate) = match parent.and_then(|p| self.cultures.get(p as usize)) {
            Some(p) => (p.know.clone(), p.names.clone(), p.climate.unwrap_or(Climate::of(traits))),
            None => (Know::default(), BTreeMap::new(), Climate::of(traits)),
        };
        let landmass = self.land.landmass.get(home).copied().unwrap_or(NO_FEATURE);
        self.cultures.push(Culture {
            id,
            name,
            custom_name: false,
            llm: false,
            meaning: String::new(),
            parent,
            born: self.year,
            vanished: None,
            language,
            mobility,
            cohesion,
            aggression,
            curiosity,
            know,
            climate: Some(climate),
            names,
            color: culture_color(&mut rng),
            home: home as u32,
            lands: if landmass == NO_FEATURE { Vec::new() } else { vec![landmass] },
            war_year: None,
            peak_pop: 0.0,
            pop: 0.0,
            regions: 0,
            access: Vec::new(),
            needs: [0.0; NEEDS],
            rivers: false,
            terrain: [0.0; 3],
        });
        id
    }

    /// The materials of region `r`: its minerals and plants (worked out once)
    /// plus the animals living there now.
    pub(crate) fn region_mats(&mut self, r: usize) -> Vec<u32> {
        if self.rmats[r].is_empty() && self.land.km2[r] > 0.0 {
            let mut v: Vec<u32> = self.land.minerals[r].iter().filter(|&&(_, share)| share >= 0.02).map(|&(k, _)| k as u32).collect();
            let lm = self.land.landmass[r];
            if let Some(fl) = self.land.flora[r] {
                for kind in [PlantKind::Wood, PlantKind::Fibre, PlantKind::Staple, PlantKind::Herb] {
                    if let Some(id) = self.materials.plant(self.seed, lm, fl, kind, (self.land.temp[r], self.land.moist[r])) {
                        v.push(id);
                    }
                }
            }
            self.rmats[r] = v;
        }
        // Rust: `iter().chain(..)` joins two iterators; `.copied()` turns &u32 into u32; collect builds a new Vec.
        self.rmats[r].iter().chain(self.fauna[r].iter()).copied().collect()
    }

    /// Works out which materials each culture can reach: those in its own
    /// regions, plus those of its polities' trading partners.
    pub fn refresh_access_all(&mut self) {
        let n = self.cultures.len();
        let mut sets: Vec<Vec<u32>> = vec![Vec::new(); n];
        // Rust: a Vec<bool> per culture as a quick "already added" check.
        let mut seen: Vec<Vec<bool>> = Vec::new();
        let mut rivers = vec![false; n];
        for r in 0..COUNT {
            let c = self.culture_of[r];
            if c == NONE {
                continue;
            }
            let mats = self.region_mats(r);
            let ci = c as usize;
            if self.land.river[r] > 0.15 {
                rivers[ci] = true;
            }
            add_all(&mut sets, &mut seen, ci, &mats, self.materials.list.len());
            // Trading partners' goods reach this culture too.
            let o = self.owner[r];
            if o != NONE {
                let partners: Vec<u32> = self.trade.iter().filter_map(|&(a, b)| if a == o { Some(b) } else if b == o { Some(a) } else { None }).collect();
                for p in partners {
                    if let Some(pc) = self.polities.get(p as usize).map(|p| p.culture) {
                        add_all(&mut sets, &mut seen, pc as usize, &mats, self.materials.list.len());
                    }
                }
            }
        }
        // Kept beasts and sown crops travel with their people.
        for (ci, c) in self.cultures.iter_mut().enumerate() {
            let mut a = std::mem::take(&mut sets[ci]);
            for &m in c.know.crops.iter().chain(&c.know.beasts).chain(&c.know.metals) {
                if !a.contains(&m) {
                    a.push(m);
                }
            }
            a.sort_unstable();
            c.access = a;
            c.rivers = rivers[ci];
        }
    }

    /// Moves each culture's climate (see [`Climate`]) a step toward the
    /// average climate of the lands its people live in, weighting every
    /// person the same, farmer or forager.
    pub(crate) fn adapt_cultures(&mut self) {
        // Per culture: [people, people × temperature, × moisture, × tree cover].
        let mut acc = vec![[0.0f64; 4]; self.cultures.len()];
        for r in 0..COUNT {
            let c = self.culture_of[r];
            if c == NONE || self.pop[r] <= 0.0 {
                continue;
            }
            let p = self.pop[r] as f64;
            let a = &mut acc[c as usize];
            a[0] += p;
            a[1] += p * self.land.temp[r] as f64;
            a[2] += p * self.land.moist[r] as f64;
            a[3] += p * self.land.cover[r] as f64;
        }
        for (c, a) in self.cultures.iter_mut().zip(&acc) {
            if a[0] <= 0.0 {
                continue;
            }
            let mut k = c.climate();
            let w = a[0];
            k.temp_opt += ADAPT_RATE * ((a[1] / w) as f32 - k.temp_opt);
            k.moist_opt += ADAPT_RATE * ((a[2] / w) as f32 - k.moist_opt);
            k.forest += ADAPT_RATE * ((a[3] / w) as f32 - k.forest);
            c.climate = Some(k);
        }
    }

    /// Takes stock of what presses on each culture.
    pub(crate) fn refresh_needs(&mut self, life: &life::Biosphere) {
        let n = self.cultures.len();
        let traits = life.species[self.people as usize].traits;
        // Per culture: [pop, k, cold, dry, coast, settled, big polity, urban, rugged]
        let mut acc = vec![[0.0f64; 9]; n];
        for r in 0..COUNT {
            let c = self.culture_of[r];
            if c == NONE {
                continue;
            }
            let p = self.pop[r] as f64;
            let f = &self.food[r];
            let a = &mut acc[c as usize];
            a[0] += p;
            a[1] += f.k as f64;
            if self.land.temp[r] < self.cultures[c as usize].climate().temp_opt - 0.6 * traits.temp_tol {
                a[2] += p;
            }
            if self.land.moist[r] < 0.3 {
                a[3] += p;
            }
            if self.land.coast[r] > 0.1 {
                a[4] += p;
            }
            a[5] += p * f.settled as f64;
            a[8] += p * self.land.rugged[r] as f64;
            let s = self.settlement_of[r];
            if s != NONE {
                a[7] += self.settlements[s as usize].pop as f64;
            }
        }
        for p in self.living_polities() {
            let a = &mut acc[p.culture as usize];
            a[6] = a[6].max(p.regions as f64);
        }
        let year = self.year;
        for (ci, c) in self.cultures.iter_mut().enumerate() {
            let a = acc[ci];
            if a[0] <= 0.0 {
                continue;
            }
            let pop = a[0];
            let crowd = (pop / a[1].max(1.0)) as f32;
            let caps = &c.know.caps;
            let settled = (a[5] / pop) as f32;
            let urban = (a[7] / pop) as f32;
            let mut v = [0.0f32; NEEDS];
            v[Need::Hunger as usize] = 0.2 + ((crowd - 0.5) * 2.0).clamp(0.0, 1.2);
            v[Need::Cold as usize] = (a[2] / pop) as f32 * 1.2 + 0.1;
            v[Need::Drought as usize] = (a[3] / pop) as f32 * if caps.get(Cap::Crop) > 0.0 { 1.0 } else { 0.4 };
            v[Need::Storage as usize] = 0.15 + 0.6 * settled + 0.2 * (caps.get(Cap::Crop) > 0.0) as u8 as f32;
            v[Need::Shelter as usize] = 0.8 * settled;
            v[Need::Travel as usize] = (a[4] / pop) as f32 * 0.6 * crowd.min(1.5) + 0.15 * (c.regions > 25) as u8 as f32;
            v[Need::War as usize] = if c.war_year.is_some_and(|y| year.saturating_sub(y) < 60) { 1.0 } else { 0.05 + 0.1 * c.aggression };
            v[Need::Order as usize] = (a[6] as f32 / (3.0 + 8.0 * caps.get(Cap::Records))).clamp(0.0, 1.5);
            v[Need::Sickness as usize] = (urban * 4.0).clamp(0.0, 1.0);
            v[Need::Labour as usize] = if caps.get(Cap::Crop) > 0.0 { 0.25 + 0.4 * ((pop / 1e6) as f32).min(1.0) } else { 0.05 };
            v[Need::Wonder as usize] = 0.2 + 0.3 * c.curiosity + 0.3 * urban.min(1.0);
            c.needs = v;
            c.terrain = [(a[2] / pop) as f32, (a[8] / pop) as f32, (a[4] / pop) as f32];
        }
    }

    /// Each culture may invent something this year.
    pub(crate) fn invent(&mut self, rng: &mut Rng) {
        for ci in 0..self.cultures.len() {
            let c = &self.cultures[ci];
            if c.vanished.is_some() || c.pop <= 0.0 {
                continue;
            }
            let caps = &c.know.caps;
            let partners = self.trade_partners_of_culture(ci as u32) as f32;
            // More minds, more tries, with diminishing returns (the 0.4 power, capped: past a
            // few million people, it's records, trade and curiosity that make the difference).
            // (0.0016: there are many techniques, rival routes among them, to spread the tries over.)
            let lambda = 0.0016
                * (c.pop as f32 / 1000.0).max(0.1).powf(0.4).min(20.0)
                * (1.0 + 1.2 * caps.get(Cap::Records))
                * (1.0 + 0.2 * partners.min(6.0))
                * (0.6 + 0.8 * c.curiosity);
            if rng.f64() as f32 >= 1.0 - (-lambda).exp() {
                continue;
            }
            // Pick a need in proportion to how hard it presses (sometimes just curiosity).
            let need = if rng.f64() < 0.15 {
                Need::Wonder
            } else {
                let total: f32 = c.needs.iter().sum();
                let mut x = rng.f64() as f32 * total.max(1e-6);
                let mut pick = Need::Wonder;
                for n in Need::ALL {
                    x -= c.needs[n as usize];
                    if x <= 0.0 {
                        pick = n;
                        break;
                    }
                }
                pick
            };
            if let Some(cand) = self.best_invention(ci, need, None, rng) {
                // Harder techniques take many tries, and a people invested in a rival route resists this one.
                let lock = self.cultures[ci].lock_in(cand.technique) as f64;
                if rng.f64() < 0.42f64.powi(cand.technique.tier() as i32) * lock {
                    self.adopt(ci, cand, true);
                }
            }
        }
    }

    /// What culture `ci` knows and the circumstances that open techniques up.
    pub(crate) fn ctx(&self, ci: usize) -> Ctx<'_> {
        let c = &self.cultures[ci];
        let (settled, polity, war) = self.ctx_flags(ci);
        Ctx {
            caps: &c.know.caps,
            techs: c.know.techs,
            metals: &c.know.metals,
            settled,
            polity,
            war,
            rivers: c.rivers,
            beast: c.know.beast_strength(&self.materials),
            cold: c.terrain[0],
            rugged: c.terrain[1],
            coast: c.terrain[2],
        }
    }

    /// The circumstances of culture `ci` that open techniques up.
    fn ctx_flags(&self, ci: usize) -> (bool, bool, bool) {
        let settled = self.settlements.iter().any(|s| s.culture == ci as u32 && s.abandoned.is_none());
        let polity = self.living_polities().any(|p| p.culture == ci as u32);
        let war = self.cultures[ci].war_year.is_some();
        (settled, polity, war)
    }

    /// What culture `ci` could invent to answer `need` (only technique `only`, if given).
    pub(crate) fn best_invention(&self, ci: usize, need: Need, only: Option<Technique>, rng: &mut Rng) -> Option<Candidate> {
        let c = &self.cultures[ci];
        let ctx = self.ctx(ci);
        let mut cands: Vec<Candidate> = Vec::new();
        for t in Technique::ALL {
            if only.is_some_and(|o| o != t) || !t.unlocked(&ctx) {
                continue;
            }
            // The best few materials for each slot.
            let mut slots: Vec<Vec<(f32, u32)>> = Vec::new();
            for s in 0..t.slots() {
                let mut v: Vec<(f32, u32)> = c
                    .access
                    .iter()
                    .map(|&m| (t.score(s, self.materials.get(m), &ctx), m))
                    .filter(|&(q, _)| q > 0.05)
                    .collect();
                v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
                v.truncate(3);
                slots.push(v);
            }
            if slots.iter().any(|v| v.is_empty()) {
                continue;
            }
            // Every combination of the shortlisted materials (one or two slots).
            let combos: Vec<Vec<(f32, u32)>> = if slots.len() == 1 {
                slots[0].iter().map(|&x| vec![x]).collect()
            } else {
                let mut out = Vec::new();
                for &a in &slots[0] {
                    for &b in &slots[1] {
                        // An alloy needs two different metals.
                        if t == Technique::Alloy && a.1 == b.1 {
                            continue;
                        }
                        out.push(vec![a, b]);
                    }
                }
                out
            };
            for combo in combos {
                let mats: Vec<u32> = combo.iter().map(|x| x.1).collect();
                // Not the same thing twice.
                if c.know.inventions.iter().any(|&i| self.inventions[i as usize].technique == t && self.inventions[i as usize].materials == mats) {
                    continue;
                }
                let q = combo.iter().map(|x| x.0).sum::<f32>() / combo.len() as f32;
                let refs: Vec<&crate::materials::Material> = mats.iter().map(|&m| self.materials.get(m)).collect();
                let effects = t.effects(q, &refs, &ctx);
                let gain = c.know.gain(t, &effects, need);
                let ok = if only.is_some() { true } else { gain > 0.06 };
                if ok {
                    cands.push(Candidate { technique: t, materials: mats, quality: q, effects, need, gain: gain.max(1e-3) });
                }
            }
        }
        if cands.is_empty() {
            return None;
        }
        if only.is_some() {
            // Founding knowledge: simply the best materials.
            return cands.into_iter().max_by(|a, b| a.quality.total_cmp(&b.quality));
        }
        // The better an answer, the likelier it is found (in proportion to gain²).
        let total: f32 = cands.iter().map(|k| k.gain * k.gain).sum();
        let mut x = rng.f64() as f32 * total;
        for k in &cands {
            x -= k.gain * k.gain;
            if x <= 0.0 {
                return Some(k.clone());
            }
        }
        cands.pop()
    }

    /// Records a new invention by culture `ci`.
    pub(crate) fn adopt(&mut self, ci: usize, cand: Candidate, record: bool) {
        let id = self.inventions.len() as u32;
        let t = cand.technique;
        for &m in &cand.materials {
            self.ensure_named(ci, m);
        }
        let main = cand.materials[t.main_slot().min(cand.materials.len() - 1)];
        let mname = self.material_name(ci, main);
        let name = t.noun().replace("{}", &mname);
        let what = self.materials.get(main).what.clone();
        let description = format!("{}, using {mname} ({what}).", language::capitalise(t.gloss()));
        let first = self.firsts & t.bit() == 0;
        let new_to_them = !self.cultures[ci].know.knows(t);
        self.firsts |= t.bit();
        self.inventions.push(Invention {
            id,
            technique: t,
            materials: cand.materials,
            need: cand.need,
            quality: cand.quality,
            effects: cand.effects,
            culture: ci as u32,
            year: self.year,
            name,
            description,
            custom_name: false,
            llm: false,
        });
        let winged = self.traits.flight;
        let c = &mut self.cultures[ci];
        c.know.inventions.push(id);
        c.know.recompute(&self.inventions, &self.materials, winged);
        self.ask(Ask::Invention(id));
        if record {
            let importance = if first && t.major() {
                TURNING
            } else if first || (new_to_them && t.major()) {
                NOTABLE
            } else {
                MINOR
            };
            let place = self.land.site.get(self.cultures[ci].home as usize).copied().filter(|&s| s != crate::land::NO_CELL);
            self.record(EntryKind::Invention { invention: id, first }, importance, place);
        }
        self.changes += 1;
    }

    /// What culture `ci` calls material `m` (a placeholder if it has no name yet).
    pub fn material_name(&self, ci: usize, m: u32) -> String {
        // Rust: `.get(&m)` looks up a BTreeMap by key reference; `map_or` gives a fallback.
        self.cultures.get(ci).and_then(|c| c.names.get(&m)).map_or_else(|| "?".to_string(), |n| n.name.clone())
    }

    /// Gives material `m` a name in culture `ci`'s language, if it has none.
    pub(crate) fn ensure_named(&mut self, ci: usize, m: u32) {
        let c = &mut self.cultures[ci];
        if c.names.contains_key(&m) {
            return;
        }
        let mut rng = Rng::derive(c.language.seed, 0xA7 + m as u64);
        let name = c.language.word(&mut rng);
        c.names.insert(m, MatName { name, what: String::new(), llm: false });
        self.ask(Ask::Material { culture: ci as u32, material: m });
    }

    /// How many polities trade with polities of culture `ci`.
    pub(crate) fn trade_partners_of_culture(&self, ci: u32) -> usize {
        self.trade
            .iter()
            .filter(|&&(a, b)| {
                let ca = self.polities.get(a as usize).map(|p| p.culture);
                let cb = self.polities.get(b as usize).map(|p| p.culture);
                ca == Some(ci) || cb == Some(ci)
            })
            .count()
    }

    /// Regions out of touch with their culture's heart drift away, and in
    /// time become a new culture.
    pub(crate) fn drift_apart(&mut self, rng: &mut Rng) {
        let n = self.cultures.len();
        for ci in 0..n {
            if self.cultures[ci].vanished.is_some() {
                continue;
            }
            let c = &self.cultures[ci];
            let caps = &c.know.caps;
            // How far (in regions) a culture holds together: farther with transport, boats and writing.
            let reach = 5.0 + 3.0 * caps.get(Cap::Haul) + 0.3 * caps.get(Cap::Boat).min(10.0) + 3.0 * caps.get(Cap::Records) + 3.0 * c.cohesion;
            let boat = caps.get(Cap::Boat);
            // The heart: the most populous region of the culture.
            let Some(heart) = (0..COUNT).filter(|&r| self.culture_of[r] == ci as u32).max_by(|&a, &b| self.pop[a].total_cmp(&self.pop[b])) else {
                // No regions left: the culture is gone.
                if self.cultures[ci].pop <= 0.0 || self.cultures[ci].regions == 0 {
                    self.cultures[ci].vanished = Some(self.year);
                    self.record(EntryKind::Vanished { culture: ci as u32 }, NOTABLE, None);
                }
                continue;
            };
            // Distance from the heart over the culture's own regions (land steps and boat crossings).
            let mut dist = vec![u16::MAX; COUNT];
            dist[heart] = 0;
            let mut q = VecDeque::from([heart]);
            while let Some(r) = q.pop_front() {
                let d = dist[r] + 1;
                let mut visit = |nb: usize| {
                    if self.culture_of[nb] == ci as u32 && dist[nb] == u16::MAX {
                        dist[nb] = d;
                        q.push_back(nb);
                    }
                };
                self.land.for_walk(r, &mut visit);
                for &(nb, hops) in &self.land.sea[r] {
                    if (hops as f32) <= boat {
                        visit(nb as usize);
                    }
                }
            }
            for r in 0..COUNT {
                if self.culture_of[r] != ci as u32 {
                    continue;
                }
                if dist[r] == u16::MAX || dist[r] as f32 > reach {
                    self.drift[r] = self.drift[r].saturating_add(20);
                } else {
                    self.drift[r] = self.drift[r].saturating_sub(40);
                }
            }
            // A connected cluster that has drifted long enough becomes a new culture.
            let mut seen = vec![false; COUNT];
            for start in 0..COUNT {
                if self.culture_of[start] != ci as u32 || self.drift[start] < 500 || seen[start] {
                    continue;
                }
                let mut cluster = Vec::new();
                let mut q = VecDeque::from([start]);
                seen[start] = true;
                while let Some(r) = q.pop_front() {
                    cluster.push(r);
                    self.land.for_walk(r, |nb| {
                        if self.culture_of[nb] == ci as u32 && self.drift[nb] >= 300 && !seen[nb] {
                            seen[nb] = true;
                            q.push_back(nb);
                        }
                    });
                }
                let pop: f32 = cluster.iter().map(|&r| self.pop[r]).sum();
                if pop < 5000.0 || cluster.len() < 3 {
                    continue;
                }
                let home = *cluster.iter().max_by(|&&a, &&b| self.pop[a].total_cmp(&self.pop[b])).unwrap();
                let lang = self.cultures[ci].language.mutate(self.seed ^ rng.next_u64());
                let traits = self.traits;
                let child = self.new_culture(Some(ci as u32), lang, home, &traits);
                for &r in &cluster {
                    self.culture_of[r] = child;
                    self.drift[r] = 0;
                }
                // The people who left aren't a collapse of the parent: move their share of its peak too.
                let moved = pop as f64;
                let parent = &mut self.cultures[ci];
                parent.peak_pop = (parent.peak_pop - moved).max(0.0);
                self.cultures[child as usize].peak_pop = moved;
                let place = Some(self.land.site[home]).filter(|&s| s != crate::land::NO_CELL);
                self.record(EntryKind::Split { parent: ci as u32, child }, NOTABLE, place);
                self.ask(Ask::Culture(child));
            }
        }
        self.refresh_access_all();
    }
}

// Adds `mats` to culture `ci`'s set, skipping ones already there.
fn add_all(sets: &mut [Vec<u32>], seen: &mut Vec<Vec<bool>>, ci: usize, mats: &[u32], n_mats: usize) {
    if seen.len() <= ci {
        seen.resize(ci + 1, Vec::new());
    }
    if seen[ci].len() < n_mats {
        seen[ci].resize(n_mats, false);
    }
    for &m in mats {
        let m = m as usize;
        if m < seen[ci].len() && !seen[ci][m] {
            seen[ci][m] = true;
            sets[ci].push(m as u32);
        }
    }
}

/// Whether a material is a mineral (for descriptions).
pub fn is_mineral(src: &Source) -> bool {
    matches!(src, Source::Mineral(_))
}
