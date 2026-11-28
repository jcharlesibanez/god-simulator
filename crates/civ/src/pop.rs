//! Population: how many people each region can feed, how they grow, and
//! how they move.
//!
//! Food comes from what is really there:
//! - **wild plants** and **game** from the life simulation (overhunted or
//!   overgrazed land feeds fewer foragers),
//! - **fish** along coasts and rivers,
//! - **crops** the culture has domesticated, on arable land in a climate the
//!   crop likes, watered by rain or irrigation,
//! - **herds** of beasts they keep, on open pasture.
//!
//! Their own nature matters too: a big people eats more each, a meat-eater
//! gets little from fields, and cold country is only livable with warmth.
//! Each year people grow toward what the land feeds; crowded regions send
//! people on to neighbouring land, and across the sea if their boats reach.
//! Each year the people's numbers are written back into the life simulation,
//! so wildlife feels them, and farmland pushes wild plants back.

use crate::chronicle::{EntryKind, NOTABLE};
use crate::materials;
use crate::tech::{Cap, Technique};
use crate::{Civ, NONE};
use life::env::COUNT;
use life::Biosphere;
use rayon::prelude::*;
use worldgen::rng::Rng;
use worldgen::NO_FEATURE;

/// What a region gives a culture.
#[derive(Clone, Copy, Debug, Default)]
pub struct Food {
    /// How many people it can feed.
    pub k: f32,
    /// Shares of the food from foraging (plants and game), fields, fish and herds.
    pub wild: f32,
    pub farm: f32,
    pub fish: f32,
    pub herd: f32,
    /// Share of the people who live in permanent villages.
    pub settled: f32,
}

impl Civ {
    /// Refreshes wild food and game per region from the life simulation, and
    /// (every 20 years, or where unknown) which animals live where.
    pub(crate) fn refresh_game(&mut self, life: &Biosphere) {
        let env = &life.env;
        if !env.is_ready() {
            return;
        }
        let people = self.people;
        // Game: biomass of animals of 1 kg or more, per unit of land. Each region is independent, so in parallel.
        // Rust: `(0..COUNT).into_par_iter().map(..).collect()` computes every region on the thread pool and gathers the results in order.
        self.game = (0..COUNT)
            .into_par_iter()
            .map(|r| {
                let land = env.area[r] * env.land[r];
                if land <= 0.0 {
                    return 0.0;
                }
                let sum: f32 = life
                    .species
                    .iter()
                    .filter(|s| s.is_alive() && s.id != people && s.traits.mass_kg >= 1.0 && !s.pop.is_empty())
                    .map(|s| s.pop[r])
                    .sum();
                sum / land
            })
            .collect();
        self.wild = (0..COUNT)
            .map(|r| {
                let land = env.area[r] * env.land[r];
                if land > 0.0 { life.plants[r] / land } else { 0.0 }
            })
            .collect();
        // Animals: refreshed for lived-in regions and their neighbours.
        let all = self.year.is_multiple_of(20);
        for r in 0..COUNT {
            let near = self.culture_of[r] != NONE || {
                let mut any = false;
                self.land.for_walk(r, |n| any |= self.culture_of[n] != NONE);
                any
            };
            if near && (all || self.fauna[r].is_empty()) && self.land.km2[r] > 0.0 {
                self.fauna[r] = materials::fauna_at(&mut self.materials, life, people, r);
            }
        }
    }

    /// What region `r` gives culture `ci`.
    pub fn food_for(&self, r: usize, ci: u32) -> Food {
        let land = &self.land;
        let km2 = land.km2[r];
        if km2 <= 0.0 || ci == NONE {
            return Food::default();
        }
        let c = &self.cultures[ci as usize];
        let caps = &c.know.caps;
        let t = &self.traits;
        // The species' tolerances, but this culture's own preferred climate.
        let k = c.climate();
        let (temp, moist) = (land.temp[r], land.moist[r]);
        // Water: irrigation helps most where there are rivers.
        let m_eff = moist + caps.get(Cap::Water) * (0.12 + 0.35 * land.river[r]);
        // Comfort: their own climate preferences, with cold kept off by clothes, fire and houses.
        let dt = if temp < k.temp_opt { (k.temp_opt - temp - caps.get(Cap::Warmth)).max(0.0) } else { temp - k.temp_opt } / t.temp_tol.max(1.0);
        let dm = if m_eff < k.moist_opt { (k.moist_opt - m_eff) / t.moist_tol.max(0.05) } else { (m_eff - k.moist_opt) / (2.0 * t.moist_tol.max(0.05)) };
        let habitat = 1.0 - 0.3 * (land.cover[r] - k.forest).abs();
        let comfort = (-0.5 * (dt * dt + dm * dm)).exp() * habitat;
        if comfort < 0.04 {
            return Food::default();
        }
        let meat = t.carnivory.clamp(0.0, 1.0);
        // People per km², from each source.
        let gather = 0.06 * self.wild[r] * (1.0 + caps.get(Cap::Gather)) * (1.0 - meat);
        let hunt = 0.06 * self.game[r].sqrt() * (1.0 + caps.get(Cap::Hunt)) * (0.2 + meat);
        // Fish-ponds raise fish even away from the sea and the big rivers.
        let ponds = if c.know.knows(Technique::Pond) { 0.02 } else { 0.0 };
        let fish = (0.06 * land.coast[r] + 0.04 * land.river[r] + ponds) * (0.3 + caps.get(Cap::Fish)) * (0.4 + meat);
        // Fields: the best crop they have for this climate.
        let crop = c
            .know
            .crops
            .iter()
            .map(|&k| {
                let m = self.materials.get(k);
                (0.6 * m.props.nutrition + 0.4 * m.props.tame) * m.climate_fit(temp, m_eff)
            })
            .fold(0.0f32, f32::max);
        let wet = (m_eff / 0.45).clamp(0.0, 1.0);
        // Terraces turn part of a hillside into fields.
        let arable = if c.know.knows(Technique::Terrace) { land.arable[r] + 0.5 * land.rugged[r] * (1.0 - land.arable[r]) } else { land.arable[r] };
        let farm = if crop > 0.0 {
            7.0 * arable * crop * wet * (1.0 + caps.get(Cap::Farm)) * (1.0 + 0.3 * caps.get(Cap::Power)) * (1.0 - 0.7 * meat)
        } else {
            0.0
        };
        // Herds: the best beast they keep for this climate.
        let beast = c
            .know
            .beasts
            .iter()
            .map(|&k| {
                let m = self.materials.get(k);
                m.props.tame.max(0.3) * (0.5 + 0.5 * m.props.nutrition) * m.climate_fit(temp, moist)
            })
            .fold(0.0f32, f32::max);
        let herd = if beast > 0.0 { 0.9 * land.pasture[r] * beast * (1.0 + caps.get(Cap::Herd)) } else { 0.0 };
        let total = gather + hunt + fish + farm + herd;
        if total <= 0.0 {
            return Food::default();
        }
        // Food each person needs: more for big bodies (Kleiber's law) and in the cold.
        let need = (t.mass_kg / 60.0).max(0.05).powf(0.75) * (1.0 + 0.012 * (12.0 - temp).max(0.0));
        let k = total * comfort * km2 / need;
        let (wild, farm_s, fish_s, herd_s) = ((gather + hunt) / total, farm / total, fish / total, herd / total);
        // Who stays put: farmers do; fishers and foragers once they can store food.
        let store = caps.get(Cap::Store);
        let settled = ((farm_s + 0.3 * herd_s + fish_s * (store / 0.3).min(1.0) * 0.8 + wild * (store / 0.5).min(1.0) * 0.35)
            * (0.5 + 0.7 * t.sociality))
            .clamp(0.0, 1.0);
        Food { k, wild, farm: farm_s, fish: fish_s, herd: herd_s, settled }
    }

    /// Recomputes food for every lived-in region.
    pub(crate) fn refresh_food(&mut self, _life: &Biosphere) {
        if self.food.len() != COUNT {
            self.food = vec![Food::default(); COUNT];
        }
        // Rust: collect into a Vec first: `food_for` borrows all of self, so it can't run while self.food is borrowed mutably.
        let fresh: Vec<(usize, Food)> = (0..COUNT).filter(|&r| self.culture_of[r] != NONE).map(|r| (r, self.food_for(r, self.culture_of[r]))).collect();
        for (r, f) in fresh {
            self.food[r] = f;
        }
    }

    /// One year of growth (or decline) everywhere.
    pub(crate) fn grow(&mut self) {
        for r in 0..COUNT {
            let p = self.pop[r];
            let c = self.culture_of[r];
            if p <= 0.0 || c == NONE {
                continue;
            }
            let caps = &self.cultures[c as usize].know.caps;
            let k = self.food[r].k;
            let heal = caps.get(Cap::Heal);
            let rate = 0.012 + 0.008 * caps.get(Cap::Crop).min(1.0) + 0.004 * heal.min(2.0);
            // Crowded towns breed sickness, unless medicine keeps it down.
            let s = self.settlement_of[r];
            let urban = if s != NONE { (self.settlements[s as usize].pop / p).min(1.0) } else { 0.0 };
            let sick = 0.012 * urban / (1.0 + heal);
            let next = if k <= 1.0 {
                p * 0.8
            } else if p < k {
                p + (rate - sick) * p * (1.0 - p / k)
            } else {
                // Hunger: numbers fall back toward what the land feeds.
                p - 0.08 * (p - k)
            };
            if next < 5.0 {
                self.pop[r] = 0.0;
                self.culture_of[r] = NONE;
                self.drift[r] = 0;
            } else {
                self.pop[r] = next;
            }
        }
    }

    /// People move from crowded regions to roomier ones nearby (by land, or by
    /// sea within their boats' reach). They don't wander into other polities.
    pub(crate) fn migrate(&mut self, life: &Biosphere, rng: &mut Rng) {
        let _ = life;
        // (from, to, people, culture, by sea)
        let mut flows: Vec<(usize, usize, f32, u32, bool)> = Vec::new();
        let mut cand: Vec<(usize, f32, bool)> = Vec::new();
        for r in 0..COUNT {
            let p = self.pop[r];
            let ci = self.culture_of[r];
            if p <= 0.0 || ci == NONE {
                continue;
            }
            let f = self.food[r];
            let crowd = p / f.k.max(1.0);
            if crowd < 0.4 {
                continue;
            }
            let c = &self.cultures[ci as usize];
            // Foragers range widely; settled folk move less.
            let mobility = (0.4 + 0.8 * c.mobility) * (1.0 - 0.75 * f.settled);
            let out = p * 0.1 * mobility * (crowd - 0.35).min(1.0);
            if out < 1.0 {
                continue;
            }
            let boat = c.know.caps.get(Cap::Boat);
            let own = self.owner[r];
            cand.clear();
            // Rust: a closure scoring one possible destination; it returns Option<f32> (None = not allowed).
            let score = |n: usize, by_sea: bool| -> Option<f32> {
                let o = self.owner[n];
                let nc = self.culture_of[n];
                if o != NONE && o != own {
                    return None;
                }
                let kn = if nc == ci { self.food[n].k } else if nc == NONE || o == NONE { self.food_for(n, ci).k } else { return None };
                let room = kn - self.pop[n];
                if room <= kn * 0.2 || kn < 30.0 {
                    return None;
                }
                Some(room * if by_sea { 0.25 } else { 1.0 })
            };
            self.land.for_walk(r, |n| {
                if let Some(s) = score(n, false) {
                    cand.push((n, s, false));
                }
            });
            if boat >= 1.0 {
                for &(n, d) in &self.land.sea[r] {
                    // Rust: `continue` inside a for loop skips to the next landing.
                    if (d as f32) > boat || cand.iter().any(|&(x, _, _)| x == n as usize) {
                        continue;
                    }
                    if let Some(s) = score(n as usize, true) {
                        cand.push((n as usize, s, true));
                    }
                }
            }
            let total: f32 = cand.iter().map(|x| x.1).sum();
            if total <= 0.0 {
                continue;
            }
            for &(n, s, sea) in &cand {
                let amt = out * s / total;
                if amt >= 1.0 {
                    flows.push((r, n, amt, ci, sea));
                }
            }
        }
        // Apply all moves at once, so no one moves twice in a step.
        for (from, to, amt, ci, sea) in flows {
            let amt = amt.min(self.pop[from] * 0.5);
            if amt < 1.0 {
                continue;
            }
            self.pop[from] -= amt;
            let before = self.pop[to];
            let old = self.culture_of[to];
            self.pop[to] += amt;
            // Newcomers take over a region they outnumber.
            if old == NONE || (old != ci && amt > before) {
                self.culture_of[to] = ci;
                self.food[to] = self.food_for(to, ci);
                self.drift[to] = self.drift[from];
                self.note_landfall(ci, to, sea);
            }
        }
        let _ = rng;
    }

    // A culture arriving on a landmass it hasn't reached before (news only if they came by sea).
    fn note_landfall(&mut self, ci: u32, r: usize, by_sea: bool) {
        let lm = self.land.landmass[r];
        if lm == NO_FEATURE || self.cultures[ci as usize].lands.contains(&lm) {
            return;
        }
        self.cultures[ci as usize].lands.push(lm);
        if !by_sea {
            return;
        }
        let land = self.land_names.get(&lm).cloned().unwrap_or_else(|| "a new land".into());
        let place = Some(self.land.site[r]).filter(|&s| s != crate::land::NO_CELL);
        self.record(EntryKind::Crossing { culture: ci, land }, NOTABLE, place);
    }

    /// Writes the people's numbers into the life simulation: their foraging
    /// presence as biomass (so they eat and hunt like other animals), and
    /// cleared farmland.
    pub fn write_back(&mut self, life: &mut Biosphere) {
        let env = &life.env;
        if !env.is_ready() {
            return;
        }
        let mass = self.traits.mass_kg.max(1.0);
        let mut cleared = vec![0.0f32; COUNT];
        let mut bio = vec![0.0f32; COUNT];
        for r in 0..COUNT {
            let p = self.pop[r];
            if p < 1.0 || env.land[r] <= 0.0 {
                continue;
            }
            let f = self.food[r];
            // Everyone counts a little (they all eat), foragers fully.
            let share = (f.wild + 0.15 * (1.0 - f.wild)).clamp(0.15, 1.0);
            let b = p * mass * share / life::species::KG_PER_UNIT as f32 / env.area[r].max(0.05);
            // Always enough to register as present, so their bands show on the map.
            bio[r] = b.max(env.present[r] * 1.5);
            let crowd = (p / f.k.max(1.0)).min(1.0);
            cleared[r] = (f.farm * crowd * self.land.arable[r] * 0.9).clamp(0.0, 0.85);
        }
        if let Some(s) = life.species.get_mut(self.people as usize)
            && s.is_alive() {
                s.managed = true;
                s.pop = bio;
            }
        life.cleared = cleared;
        life.changes += 1;
    }
}
