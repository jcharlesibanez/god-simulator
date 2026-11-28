//! How knowledge moves between cultures, and how it is lost.
//!
//! - **Choosy diffusion**: every few years, cultures in contact (shared
//!   borders, boats, trade) may pass on one idea. How readily depends on the
//!   learner's curiosity, how alike their languages are, whether they are at
//!   war (then crafts of war still spread, little else does), whether they
//!   already meet that need well, whether they are invested in a rival route
//!   ([`Culture::lock_in`]), and whether they have what the idea rests on (no
//!   engines for a people who can't yet smelt).
//! - **Rebuilt, not copied** (stimulus diffusion): a learner often takes only
//!   the idea and makes it from its own best materials. Curious peoples copy
//!   designs exactly when they can get the materials; traditional ones
//!   mostly remake them their own way. So contact spreads techniques without
//!   making everyone's technology the same.
//! - **Forgetting**, checked every 20 years:
//!   - *Isolation*: too few minds (people, records and trade partners) to keep
//!     a hard craft alive, and no neighbour in steady contact who still knows it, and it fades
//!     (as Tasmania's islanders lost bone tools and fishing).
//!   - *Collapse*: a people fallen far below its peak may lose crafts in the
//!     turmoil.
//!   - *Conquest*: when a people's main state falls to foreigners, records-based
//!     knowledge the conquerors don't share can be lost with it.
//!
//!   Losing a craft also loses what it alone made possible (lose smelting and
//!   forging goes too).

use crate::chronicle::{EntryKind, MINOR, NOTABLE};
use crate::culture::Culture;
use crate::tech::{Cap, Technique};
use crate::{Civ, NONE};
use life::env::COUNT;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use worldgen::rng::Rng;

/// Why a culture lost a craft.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loss {
    Isolation,
    Collapse,
    Conquest,
}

/// Crafts that live in records and the people who keep them, lost when a state is overrun.
const LEARNED: [Technique; 9] = [
    Technique::Print,
    Technique::Lens,
    Technique::Refine,
    Technique::Clockwork,
    Technique::Signal,
    Technique::Mark,
    Technique::Knot,
    Technique::Pigeon,
    Technique::Cell,
];

impl Civ {
    /// Neighbouring and trading cultures learn from each other (see the module docs).
    pub(crate) fn diffuse(&mut self, rng: &mut Rng) {
        let n = self.cultures.len();
        if n < 2 {
            return;
        }
        // Contact between cultures: shared borders (counted per touching pair of regions) and trade.
        let mut contact: BTreeMap<(u32, u32), f32> = BTreeMap::new();
        for r in 0..COUNT {
            let a = self.culture_of[r];
            if a == NONE {
                continue;
            }
            // Rust: a closure that records contact between this region's culture and a neighbour's.
            let mut touch = |b: u32| {
                if b != NONE && b != a {
                    *contact.entry((a.min(b), a.max(b))).or_insert(0.0) += 0.5;
                }
            };
            self.land.for_walk(r, |nb| touch(self.culture_of[nb]));
            let boat = self.cultures[a as usize].know.caps.get(Cap::Boat);
            for &(nb, d) in &self.land.sea[r] {
                if (d as f32) <= boat {
                    touch(self.culture_of[nb as usize]);
                }
            }
        }
        for &(pa, pb) in &self.trade {
            let (ca, cb) = (self.polities[pa as usize].culture, self.polities[pb as usize].culture);
            if ca != cb {
                *contact.entry((ca.min(cb), ca.max(cb))).or_insert(0.0) += 4.0;
            }
        }
        // Pairs of cultures whose polities are at war.
        let mut hostile: BTreeSet<(u32, u32)> = BTreeSet::new();
        for w in self.wars.iter().filter(|w| w.ended.is_none()) {
            let (ca, cb) = (self.polities[w.a as usize].culture, self.polities[w.b as usize].culture);
            if ca != cb {
                hostile.insert((ca.min(cb), ca.max(cb)));
            }
        }
        // Rust: `(usize, u32, u32)` = (learner, invention, teacher).
        let mut learned: Vec<(usize, u32, u32)> = Vec::new();
        for (&(a, b), &strength) in &contact {
            let war = hostile.contains(&(a, b));
            for (from, to) in [(a, b), (b, a)] {
                let (fc, tc) = (&self.cultures[from as usize], &self.cultures[to as usize]);
                if fc.vanished.is_some() || tc.vanished.is_some() || fc.know.inventions.is_empty() {
                    continue;
                }
                // Ideas cross slowly between strangers; steady contact and trade speed them up, and
                // so do curiosity and a familiar tongue.
                let open = 0.4 + 1.2 * tc.curiosity;
                let kin = fc.language.kinship(&tc.language);
                let base = 0.01 * (strength / 4.0).min(1.5) * open * (0.5 + 0.7 * kin);
                let ctx = self.ctx(to as usize);
                // Start at a random place in the teacher's list, so old inventions don't always come first.
                let list = &fc.know.inventions;
                let start = rng.below(list.len());
                for k in 0..list.len() {
                    let i = list[(start + k) % list.len()];
                    if tc.know.inventions.contains(&i) {
                        continue;
                    }
                    let inv = &self.inventions[i as usize];
                    let t = inv.technique;
                    // They can't take it up without what it rests on.
                    if !t.unlocked(&ctx) {
                        continue;
                    }
                    // Nor do they bother if they already meet that need about as well.
                    if tc.know.gain(t, &inv.effects, inv.need) < 0.02 {
                        continue;
                    }
                    let mut p = base * tc.lock_in(t);
                    if war {
                        p *= if t.martial() { 1.5 } else { 0.3 };
                    }
                    if (rng.f64() as f32) < p {
                        learned.push((to as usize, i, from));
                        // At most one idea per pair and direction each time.
                        break;
                    }
                }
            }
        }
        self.contact = contact;
        for (to, i, from) in learned {
            self.take_up(to, i, from, rng);
        }
    }

    /// Culture `to` takes up invention `i` of culture `from`: a copy if it can
    /// get the materials and is minded to, else the idea rebuilt from its own.
    pub(crate) fn take_up(&mut self, to: usize, i: u32, from: u32, rng: &mut Rng) {
        let inv = &self.inventions[i as usize];
        let (t, need) = (inv.technique, inv.need);
        let c = &self.cultures[to];
        if c.know.inventions.contains(&i) {
            return;
        }
        let can_copy = inv.materials.iter().all(|m| c.access.binary_search(m).is_ok());
        // Curious peoples copy what works; traditional ones remake it their own way.
        let copy = can_copy && rng.f64() < (0.25 + 0.65 * c.curiosity) as f64;
        let new_to_them = !c.know.knows(t);
        if !copy {
            // The idea alone: their best take on the technique with what they can reach.
            if let Some(cand) = self.best_invention(to, need, Some(t), rng)
                && cand.materials != inv.materials
            {
                if self.cultures[to].know.gain(t, &cand.effects, need) < 0.02 {
                    return;
                }
                let id = self.inventions.len() as u32;
                self.adopt(to, cand, false);
                let importance = if new_to_them && t.major() { NOTABLE } else { MINOR };
                self.record(EntryKind::Inspired { invention: id, source: i, from }, importance, None);
                return;
            }
            // Nothing of their own will do: copy it if they can, else the idea is lost on them.
            if !can_copy {
                return;
            }
        }
        for m in self.inventions[i as usize].materials.clone() {
            self.ensure_named(to, m);
        }
        let winged = self.traits.flight;
        let c = &mut self.cultures[to];
        c.know.inventions.push(i);
        c.know.recompute(&self.inventions, &self.materials, winged);
        let importance = if new_to_them && t.major() { NOTABLE } else { MINOR };
        self.record(EntryKind::Learned { invention: i, culture: to as u32, from }, importance, None);
        self.changes += 1;
    }

    /// Notes that polity `loser` of culture `lc` fell to a polity of culture
    /// `wc`; if it was a big part of its people, learning may be lost (see `forget`).
    pub(crate) fn note_conquest(&mut self, loser: u32, lc: u32, wc: u32) {
        let (Some(p), Some(c)) = (self.polities.get(loser as usize), self.cultures.get(lc as usize)) else { return };
        if lc != wc && c.pop > 0.0 && p.pop >= 0.35 * c.pop {
            self.conquests.push((lc, wc));
        }
    }

    /// Cultures may lose crafts to isolation, collapse or conquest (see the module docs). Every 20 years.
    pub(crate) fn forget(&mut self, rng: &mut Rng) {
        // Conquests since the last check.
        for (lc, wc) in std::mem::take(&mut self.conquests) {
            if self.cultures[lc as usize].vanished.is_some() || rng.f64() >= 0.5 {
                continue;
            }
            let (loser, winner) = (&self.cultures[lc as usize], &self.cultures[wc as usize]);
            // The highest learned craft the conquerors don't keep alive themselves.
            if let Some(&t) = LEARNED.iter().filter(|&&t| loser.know.knows(t) && !winner.know.knows(t)).max_by_key(|t| t.tier()) {
                self.lose(lc as usize, t, Loss::Conquest);
            }
        }
        for ci in 0..self.cultures.len() {
            let c = &self.cultures[ci];
            if c.vanished.is_some() || c.pop <= 0.0 {
                continue;
            }
            let pop = c.pop;
            // Isolation: how many minds keep crafts alive (people, helped by records and trade).
            let partners = self.trade_partners_of_culture(ci as u32).min(8) as f64;
            let minds = pop * (1.0 + 2.0 * c.know.caps.get(Cap::Records) as f64) * (1.0 + 0.25 * partners);
            let most = (minds.max(1.0).log10() - 1.3) as f32;
            let fading = Technique::ALL
                .iter()
                .copied()
                .filter(|&t| t.tier() > 0 && t.tier() as f32 > most && c.know.knows(t) && !self.neighbour_knows(ci as u32, t))
                .max_by_key(|t| t.tier());
            if let Some(t) = fading
                && rng.f64() < 0.25
            {
                self.lose(ci, t, Loss::Isolation);
            }
            // Collapse: far below their peak, crafts can go in the turmoil (the harder, the likelier).
            let c = &self.cultures[ci];
            if c.peak_pop > 0.0 && pop < 0.55 * c.peak_pop && rng.f64() < 0.6 * (1.0 - pop / c.peak_pop) {
                let known: Vec<Technique> = Technique::ALL.iter().copied().filter(|&t| t.tier() >= 2 && c.know.knows(t)).collect();
                let total: u32 = known.iter().map(|t| t.tier() as u32).sum();
                if total > 0 {
                    let mut x = rng.below(total as usize) as u32;
                    if let Some(&t) = known.iter().find(|t| {
                        let w = t.tier() as u32;
                        // Rust: a stateful closure: walk down the weights until the pick falls inside one.
                        if x < w { true } else { x -= w; false }
                    }) {
                        self.lose(ci, t, Loss::Collapse);
                        // Don't lose everything at once: the next loss needs a further fall.
                        self.cultures[ci].peak_pop *= 0.9;
                    }
                }
            }
            let c = &mut self.cultures[ci];
            c.peak_pop = c.pop.max(c.peak_pop * 0.96);
        }
    }

    /// Whether a culture in steady contact with `ci` (several shared borders, or trade) knows technique `t`.
    fn neighbour_knows(&self, ci: u32, t: Technique) -> bool {
        self.contact.iter().filter(|&(_, &s)| s >= 2.0).any(|(&(a, b), _)| {
            let other = if a == ci { b } else if b == ci { a } else { return false };
            self.cultures.get(other as usize).is_some_and(|c: &Culture| c.vanished.is_none() && c.know.knows(t))
        })
    }

    /// Culture `ci` forgets technique `t` (every invention of it), and with it
    /// anything that rested on it alone.
    pub(crate) fn lose(&mut self, ci: usize, t: Technique, cause: Loss) {
        let open_before: Vec<bool> = {
            let ctx = self.ctx(ci);
            Technique::ALL.iter().map(|u| u.unlocked(&ctx)).collect()
        };
        let mut gone = vec![t];
        let winged = self.traits.flight;
        loop {
            // Rust: split borrows: read `inventions` while changing one culture.
            let (inventions, mats) = (&self.inventions, &self.materials);
            let c = &mut self.cultures[ci];
            c.know.inventions.retain(|&i| !gone.contains(&inventions[i as usize].technique));
            c.know.recompute(inventions, mats, winged);
            // What the loss closed off: crafts they knew that were open before and aren't now.
            let ctx = self.ctx(ci);
            let more: Vec<Technique> = Technique::ALL
                .iter()
                .enumerate()
                .filter(|&(k, u)| !gone.contains(u) && self.cultures[ci].know.knows(*u) && open_before[k] && !u.unlocked(&ctx))
                .map(|(_, &u)| u)
                .collect();
            if more.is_empty() {
                break;
            }
            gone.extend(more);
        }
        let place = self.culture_cell(ci as u32);
        for (k, &u) in gone.iter().enumerate() {
            // The craft itself is news if it mattered; what went with it is a footnote.
            let importance = if k == 0 && (u.major() || u.tier() >= 3) { NOTABLE } else { MINOR };
            self.record(EntryKind::Forgot { culture: ci as u32, technique: u, cause }, importance, place);
        }
        self.changes += 1;
    }
}
