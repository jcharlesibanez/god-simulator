//! Polities: peoples ruled from a capital.
//!
//! Every five years:
//! - A settlement on unclaimed land becomes the seat of a new polity (unless
//!   a polity of its own people is near enough to take it in).
//! - Polities take in the peopled land next to them, as far as they can rule
//!   from their capital. Their **reach** grows with transport, writing, the
//!   culture's cohesion and the size of the capital.
//! - Provinces beyond that reach, or of another people, may **break away**.
//!   Small neighbouring polities of one people sometimes **unite**.
//! - Neighbours at peace may begin to **trade**: they share materials,
//!   learn from each other and their towns grow.
//! - Crowded, aggressive or estranged neighbours go to **war**. Battles
//!   follow strength (people, weapons, transport, defences); the winner
//!   takes border provinces, and a polity whose capital falls may fall with it.

use crate::asks::Ask;
use crate::chronicle::{EntryKind, MINOR, NOTABLE, TURNING};
use crate::tech::Cap;
use crate::{Civ, NONE};
use life::env::COUNT;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use worldgen::rng::Rng;

/// A polity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Polity {
    pub id: u32,
    pub name: String,
    pub custom_name: bool,
    pub llm: bool,
    #[serde(default)]
    pub meaning: String,
    /// The ruling culture.
    pub culture: u32,
    /// The capital settlement.
    pub capital: u32,
    pub founded: u64,
    pub fell: Option<u64>,
    /// The polity it broke away from, if any.
    pub parent: Option<u32>,
    /// Map colour (a soft atlas tint).
    pub color: [u8; 3],
    /// Statistics, refreshed every five years.
    pub regions: u32,
    pub pop: f64,
    pub towns: u32,
}

impl Polity {
    pub fn alive(&self) -> bool {
        self.fell.is_none()
    }

    /// "City-state", "Realm" or "Empire", by size and how many peoples it rules.
    pub fn rank(&self, peoples: usize) -> &'static str {
        match (self.towns, self.regions, peoples) {
            (_, r, p) if r >= 30 || (p >= 3 && r >= 15) => "Empire",
            (t, r, _) if t <= 1 && r <= 3 => "City-state",
            _ => "Realm",
        }
    }
}

/// A war between two polities.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct War {
    /// The attacker and the defender.
    pub a: u32,
    pub b: u32,
    pub began: u64,
    pub ended: Option<u64>,
}

// Soft atlas colours for polities (pinks, ochres, greens, blues, lilacs…).
pub const PALETTE: [[u8; 3]; 12] = [
    [232, 156, 146],
    [238, 190, 120],
    [218, 216, 128],
    [166, 208, 132],
    [130, 200, 180],
    [140, 180, 228],
    [184, 160, 222],
    [228, 156, 200],
    [210, 150, 112],
    [160, 192, 100],
    [240, 212, 100],
    [120, 168, 196],
];

impl Civ {
    /// Five years of politics.
    pub(crate) fn politics(&mut self, rng: &mut Rng) {
        self.refresh_stats();
        self.claim_settlements(rng);
        self.expand(rng);
        self.break_away(rng);
        self.unite(rng);
        self.fight(rng);
        self.open_trade(rng);
        self.refresh_stats();
    }

    /// Population, regions and towns of every culture and polity; drops
    /// claims on empty land, and picks new capitals where needed.
    pub(crate) fn refresh_stats(&mut self) {
        for c in self.cultures.iter_mut() {
            c.pop = 0.0;
            c.regions = 0;
        }
        for p in self.polities.iter_mut() {
            p.regions = 0;
            p.pop = 0.0;
            p.towns = 0;
        }
        for r in 0..COUNT {
            let c = self.culture_of[r];
            if c != NONE {
                self.cultures[c as usize].pop += self.pop[r] as f64;
                self.cultures[c as usize].regions += 1;
            }
            let o = self.owner[r];
            if o == NONE {
                continue;
            }
            // Empty land without a settlement is no one's.
            if self.pop[r] <= 0.0 && self.settlement_of[r] == NONE {
                self.owner[r] = NONE;
                self.borders += 1;
                continue;
            }
            let p = &mut self.polities[o as usize];
            p.regions += 1;
            p.pop += self.pop[r] as f64;
            if self.settlement_of[r] != NONE {
                p.towns += 1;
            }
        }
        // Capitals: still standing and still theirs, or the biggest place they hold.
        for pid in 0..self.polities.len() {
            if !self.polities[pid].alive() {
                continue;
            }
            if self.polities[pid].regions == 0 {
                self.polities[pid].fell = Some(self.year);
                self.record(EntryKind::Fell { polity: pid as u32, to: NONE }, MINOR, None);
                continue;
            }
            let cap = self.polities[pid].capital;
            let ok = self.settlements.get(cap as usize).is_some_and(|s| s.alive() && self.owner[s.region as usize] == pid as u32);
            if !ok {
                let best = self.living_settlements().filter(|s| self.owner[s.region as usize] == pid as u32).max_by(|a, b| a.pop.total_cmp(&b.pop)).map(|s| s.id);
                match best {
                    Some(b) => self.polities[pid].capital = b,
                    None => {
                        // No towns left: the polity dissolves.
                        self.polities[pid].fell = Some(self.year);
                        // Rust: `iter_mut().filter(..)` visits only the matching entries, each as a &mut u32.
                        for o in self.owner.iter_mut().filter(|o| **o == pid as u32) {
                            *o = NONE;
                        }
                        self.borders += 1;
                        self.record(EntryKind::Fell { polity: pid as u32, to: NONE }, MINOR, None);
                    }
                }
            }
        }
        // Trade ends with war or when a partner is gone.
        // Rust: `retain` keeps only the elements the closure accepts. It's a method on Vec, but the closure needs other fields of self; collecting the decision first avoids borrowing self twice.
        // Some trade simply lapses (about one link in fifty every five years).
        let keep: Vec<bool> = self
            .trade
            .iter()
            .enumerate()
            .map(|(k, &(a, b))| {
                let lapse = (self.year / 5 + k as u64 * 7919).is_multiple_of(50);
                self.polities[a as usize].alive() && self.polities[b as usize].alive() && !self.at_war(a, b) && !lapse
            })
            .collect();
        let mut k = keep.iter();
        self.trade.retain(|_| *k.next().unwrap());
    }

    /// How far (in regions) polity `pid` can rule from its capital.
    pub fn reach(&self, pid: u32) -> f32 {
        let p = &self.polities[pid as usize];
        let c = &self.cultures[p.culture as usize];
        let caps = &c.know.caps;
        let cap_pop = self.settlements.get(p.capital as usize).map_or(0.0, |s| s.pop);
        1.5 + 1.5 * caps.get(Cap::Haul) + 2.0 * caps.get(Cap::Records) + c.cohesion + 0.5 * (1.0 + cap_pop / 5000.0).ln()
    }

    // Distance (in regions) from polity `pid`'s capital to each region it holds (u16::MAX: cut off).
    fn holdings(&self, pid: u32) -> BTreeMap<usize, u16> {
        let mut out = BTreeMap::new();
        let Some(cap) = self.settlements.get(self.polities[pid as usize].capital as usize) else { return out };
        let start = cap.region as usize;
        let boat = self.cultures[self.polities[pid as usize].culture as usize].know.caps.get(Cap::Boat).min(4.0);
        let mut q = VecDeque::from([start]);
        out.insert(start, 0u16);
        while let Some(r) = q.pop_front() {
            let d = out[&r] + 1;
            // Rust: a closure collecting the regions to visit next; it can't touch `out` itself while `out[&r]` above is still borrowed, so it fills a small Vec.
            let mut next: Vec<usize> = Vec::new();
            self.land.for_walk(r, |n| next.push(n));
            for &(n, hops) in &self.land.sea[r] {
                if (hops as f32) <= boat {
                    next.push(n as usize);
                }
            }
            for n in next {
                if self.owner[n] == pid && !out.contains_key(&n) {
                    out.insert(n, d);
                    q.push_back(n);
                }
            }
        }
        // Rust: enumerate() pairs each owner with its region index.
        for (r, _) in self.owner.iter().enumerate().filter(|&(_, &o)| o == pid) {
            out.entry(r).or_insert(u16::MAX);
        }
        out
    }

    fn new_polity(&mut self, capital: u32, parent: Option<u32>, rng: &mut Rng) -> u32 {
        let id = self.polities.len() as u32;
        let s = &self.settlements[capital as usize];
        let culture = self.culture_of[s.region as usize];
        let culture = if culture == NONE { s.culture } else { culture };
        let name = {
            let lang = &self.cultures[culture as usize].language;
            let mut rr = Rng::derive(lang.seed, 0x9071 + id as u64);
            self.unique_name(|| lang.place(&mut rr))
        };
        // A colour unlike its neighbours' where possible (the map also recolours neighbours apart).
        let color = PALETTE[(rng.below(PALETTE.len()) + id as usize) % PALETTE.len()];
        self.polities.push(Polity {
            id,
            name,
            custom_name: false,
            llm: false,
            meaning: String::new(),
            culture,
            capital,
            founded: self.year,
            fell: None,
            parent,
            color,
            regions: 0,
            pop: 0.0,
            towns: 0,
        });
        self.ask(Ask::Polity(id));
        id
    }

    /// Settlements on unclaimed land join a nearby polity of their people, or found their own.
    fn claim_settlements(&mut self, rng: &mut Rng) {
        let ids: Vec<u32> = self.living_settlements().filter(|s| self.owner[s.region as usize] == NONE && s.pop >= 400.0).map(|s| s.id).collect();
        for sid in ids {
            let r = self.settlements[sid as usize].region as usize;
            let ci = self.culture_of[r];
            // A neighbour's polity of the same people, within its reach?
            let mut join = NONE;
            self.land.for_walk(r, |n| {
                let o = self.owner[n];
                if join == NONE && o != NONE && self.polities[o as usize].culture == ci {
                    join = o;
                }
            });
            if join != NONE && rng.f64() < 0.6 {
                self.owner[r] = join;
            } else {
                let pid = self.new_polity(sid, None, rng);
                self.owner[r] = pid;
                let importance = if self.polities.iter().filter(|p| p.culture == ci).count() == 1 { NOTABLE } else { MINOR };
                let cell = Some(self.settlements[sid as usize].cell);
                self.record(EntryKind::Founded { polity: pid }, importance, cell);
            }
            self.borders += 1;
        }
    }

    /// Polities take in neighbouring peopled land within their reach.
    fn expand(&mut self, rng: &mut Rng) {
        let pids: Vec<u32> = self.living_polities().map(|p| p.id).collect();
        for pid in pids {
            let reach = self.reach(pid);
            let held = self.holdings(pid);
            let culture = self.polities[pid as usize].culture;
            let mut cands: BTreeSet<usize> = BTreeSet::new();
            for (&r, &d) in &held {
                if d as f32 + 1.0 > reach {
                    continue;
                }
                self.land.for_walk(r, |n| {
                    if self.owner[n] == NONE && self.pop[n] > 0.0 {
                        cands.insert(n);
                    }
                });
            }
            for n in cands {
                let same = self.culture_of[n] == culture;
                let p = if same { 0.35 } else { 0.12 };
                if rng.f64() < p {
                    self.owner[n] = pid;
                    self.borders += 1;
                }
            }
        }
    }

    /// Far-flung or foreign provinces with towns of their own may break away.
    fn break_away(&mut self, rng: &mut Rng) {
        let pids: Vec<u32> = self.living_polities().filter(|p| p.regions >= 3).map(|p| p.id).collect();
        for pid in pids {
            if !self.polities[pid as usize].alive() {
                continue;
            }
            let reach = self.reach(pid);
            let held = self.holdings(pid);
            let ruling = self.polities[pid as usize].culture;
            let capital = self.polities[pid as usize].capital;
            let cohesion = self.cultures[ruling as usize].cohesion;
            // The likeliest rebel: a sizeable town far away or of another people.
            let mut best: Option<(f32, u32)> = None;
            for (&r, &d) in &held {
                let sid = self.settlement_of[r];
                if sid == NONE || sid == capital || self.settlements[sid as usize].pop < 800.0 {
                    continue;
                }
                let far = if d == u16::MAX { 3.0 } else { (d as f32 - reach).max(0.0) };
                let foreign = (self.culture_of[r] != ruling) as u8 as f32;
                let score = 0.6 * far + 1.0 * foreign;
                if score > 0.0 && best.is_none_or(|(b, _)| score > b) {
                    best = Some((score, sid));
                }
            }
            let Some((score, rebel)) = best else { continue };
            let p = (0.04 * score) * (1.2 - cohesion);
            if rng.f64() as f32 >= p {
                continue;
            }
            // The rebels take the provinces nearer to them than to the old capital.
            let start = self.settlements[rebel as usize].region as usize;
            let mut dist: BTreeMap<usize, u16> = BTreeMap::from([(start, 0)]);
            let mut q = VecDeque::from([start]);
            while let Some(r) = q.pop_front() {
                let d = dist[&r] + 1;
                let mut next = Vec::new();
                self.land.for_walk(r, |n| next.push(n));
                for n in next {
                    if held.contains_key(&n) && !dist.contains_key(&n) {
                        dist.insert(n, d);
                        q.push_back(n);
                    }
                }
            }
            let new = self.new_polity(rebel, Some(pid), rng);
            let mut taken = 0;
            for (r, d) in dist {
                if d < held.get(&r).copied().unwrap_or(u16::MAX) {
                    self.owner[r] = new;
                    taken += 1;
                }
            }
            self.borders += 1;
            let cell = Some(self.settlements[rebel as usize].cell);
            let importance = if taken >= 4 { NOTABLE } else { MINOR };
            self.record(EntryKind::BrokeAway { polity: new, from: pid }, importance, cell);
        }
    }

    /// Pairs of polities whose land touches (over land, or a short sea crossing), with how much.
    fn neighbours(&self) -> BTreeMap<(u32, u32), u32> {
        let mut out: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        for r in 0..COUNT {
            let a = self.owner[r];
            if a == NONE {
                continue;
            }
            let mut add = |b: u32| {
                if b != NONE && b != a {
                    *out.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            };
            self.land.for_walk(r, |n| add(self.owner[n]));
            for &(n, hops) in &self.land.sea[r] {
                if hops <= 1 {
                    add(self.owner[n as usize]);
                }
            }
        }
        out
    }

    /// Small neighbouring polities of one people sometimes join together.
    fn unite(&mut self, rng: &mut Rng) {
        for ((a, b), _) in self.neighbours() {
            let (pa, pb) = (&self.polities[a as usize], &self.polities[b as usize]);
            if !pa.alive() || !pb.alive() || pa.culture != pb.culture || pa.regions > 5 || pb.regions > 5 || self.at_war(a, b) {
                continue;
            }
            if rng.f64() >= 0.03 {
                continue;
            }
            let (big, small) = if pa.pop >= pb.pop { (a, b) } else { (b, a) };
            let importance = if self.polities[small as usize].regions >= 3 { NOTABLE } else { MINOR };
            self.annex(big, small);
            let cell = self.settlements.get(self.polities[big as usize].capital as usize).map(|s| s.cell);
            self.record(EntryKind::Union { polity: big, absorbed: small }, importance, cell);
        }
    }

    // All of `loser`'s land passes to `winner`, and `loser` is no more.
    fn annex(&mut self, winner: u32, loser: u32) {
        for o in self.owner.iter_mut().filter(|o| **o == loser) {
            *o = winner;
        }
        self.polities[loser as usize].fell = Some(self.year);
        for w in self.wars.iter_mut().filter(|w| w.ended.is_none() && (w.a == loser || w.b == loser)) {
            w.ended = Some(self.year);
        }
        self.borders += 1;
    }

    /// How strong a polity is in war (defending adds its defences).
    fn strength(&self, pid: u32, defending: bool) -> f32 {
        let p = &self.polities[pid as usize];
        let caps = &self.cultures[p.culture as usize].know.caps;
        let base = (p.pop as f32).max(1.0).powf(0.75) * (0.4 + caps.get(Cap::Arms) + 0.2 * caps.get(Cap::Haul));
        if defending { base * (1.0 + 0.6 * caps.get(Cap::Guard)) } else { base }
    }

    /// Wars begin, are fought and end.
    fn fight(&mut self, rng: &mut Rng) {
        let year = self.year;
        // New wars between neighbours.
        for ((a, b), _) in self.neighbours() {
            if self.at_war(a, b) {
                continue;
            }
            let (pa, pb) = (&self.polities[a as usize], &self.polities[b as usize]);
            if !pa.alive() || !pb.alive() {
                continue;
            }
            // Not again so soon after the last war between them.
            let recent = self.wars.iter().any(|w| ((w.a == a && w.b == b) || (w.a == b && w.b == a)) && w.ended.is_some_and(|e| year.saturating_sub(e) < 25));
            if recent {
                continue;
            }
            let (ca, cb) = (&self.cultures[pa.culture as usize], &self.cultures[pb.culture as usize]);
            let crowd = |pid: u32| {
                let (mut p, mut k) = (0.0f32, 0.0f32);
                for r in 0..COUNT {
                    if self.owner[r] == pid {
                        p += self.pop[r];
                        k += self.food[r].k;
                    }
                }
                (p / k.max(1.0)).min(1.5)
            };
            let estranged = if pa.culture != pb.culture { 1.6 } else { 1.0 };
            let friendly = if self.trading(a, b) { 0.4 } else { 1.0 };
            let p = 0.02 * (ca.aggression + cb.aggression) * (0.5 + crowd(a).max(crowd(b))) * estranged * friendly;
            if rng.f64() as f32 >= p {
                continue;
            }
            // The bolder side attacks.
            let (att, def) = if ca.aggression * self.strength(a, false) >= cb.aggression * self.strength(b, false) { (a, b) } else { (b, a) };
            self.wars.push(War { a: att, b: def, began: year, ended: None });
            let big = self.polities[att as usize].regions >= 8 || self.polities[def as usize].regions >= 8;
            let importance = if !self.first_war { TURNING } else if big { NOTABLE } else { MINOR };
            self.first_war = true;
            for pid in [att, def] {
                let c = self.polities[pid as usize].culture;
                self.cultures[c as usize].war_year = Some(year);
            }
            let cell = self.settlements.get(self.polities[def as usize].capital as usize).map(|s| s.cell);
            self.record(EntryKind::War { attacker: att, defender: def }, importance, cell);
        }
        // Battles of the wars under way.
        let active: Vec<usize> = (0..self.wars.len()).filter(|&k| self.wars[k].ended.is_none()).collect();
        for k in active {
            let (a, b) = (self.wars[k].a, self.wars[k].b);
            if !self.polities[a as usize].alive() || !self.polities[b as usize].alive() {
                self.wars[k].ended = Some(year);
                continue;
            }
            for pid in [a, b] {
                let c = self.polities[pid as usize].culture;
                self.cultures[c as usize].war_year = Some(year);
            }
            let (sa, sb) = (self.strength(a, false), self.strength(b, true));
            let (winner, loser, ratio) = if (rng.f64() as f32) < sa / (sa + sb) { (a, b, sa / sb) } else { (b, a, sb / sa) };
            let takes = if ratio > 2.5 { 2 } else { 1 };
            for _ in 0..takes {
                if self.conquer_one(winner, loser, ratio) {
                    break;
                }
            }
            // Wars end after a while, or when one side is gone.
            let long = year.saturating_sub(self.wars[k].began) >= 10;
            if !self.polities[loser as usize].alive() {
                self.wars[k].ended = Some(year);
            } else if long && rng.f64() < 0.25 {
                self.wars[k].ended = Some(year);
                self.record(EntryKind::Peace { a, b }, MINOR, None);
            }
        }
    }

    // `winner` takes one border province of `loser`. Returns true if `loser` fell.
    fn conquer_one(&mut self, winner: u32, loser: u32, ratio: f32) -> bool {
        let lcap = self.polities[loser as usize].capital;
        let lcap_region = self.settlements.get(lcap as usize).map(|s| s.region as usize);
        let loser_regions = self.polities[loser as usize].regions;
        // Loser's provinces touching the winner's, best (with a town) first.
        let mut best: Option<(f32, usize)> = None;
        for r in 0..COUNT {
            if self.owner[r] != loser {
                continue;
            }
            let mut touches = false;
            self.land.for_walk(r, |n| touches |= self.owner[n] == winner);
            for &(n, hops) in &self.land.sea[r] {
                touches |= hops <= 1 && self.owner[n as usize] == winner;
            }
            if !touches {
                continue;
            }
            let is_cap = Some(r) == lcap_region;
            if is_cap && loser_regions > 2 && ratio < 3.0 {
                continue;
            }
            let town = self.settlement_of[r];
            let score = 1.0 + if town != NONE { 2.0 + self.settlements[town as usize].pop.log10() } else { 0.0 } + (r % 7) as f32 * 0.01;
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, r));
            }
        }
        let Some((_, r)) = best else { return false };
        self.owner[r] = winner;
        self.borders += 1;
        // The fighting costs lives on both sides of the front.
        self.pop[r] *= 0.92;
        let town = self.settlement_of[r];
        if town != NONE {
            let big = self.settlements[town as usize].kind() >= crate::settle::Kind::GreatCity;
            let importance = if big || Some(r) == lcap_region { NOTABLE } else { MINOR };
            let cell = Some(self.settlements[town as usize].cell);
            self.record(EntryKind::Captured { by: winner, settlement: town, from: loser }, importance, cell);
        }
        // Losing the capital to a much stronger foe, or the last town, ends a polity.
        if Some(r) == lcap_region {
            let towns_left = self.living_settlements().any(|s| self.owner[s.region as usize] == loser);
            if !towns_left || ratio > 1.5 {
                let importance = if loser_regions >= 3 { NOTABLE } else { MINOR };
                let (lc, wc) = (self.polities[loser as usize].culture, self.polities[winner as usize].culture);
                self.note_conquest(loser, lc, wc);
                self.annex(winner, loser);
                let cell = self.settlements.get(lcap as usize).map(|s| s.cell);
                self.record(EntryKind::Fell { polity: loser, to: winner }, importance, cell);
                return true;
            }
        }
        false
    }

    /// Neighbours at peace may begin to trade.
    fn open_trade(&mut self, rng: &mut Rng) {
        let mut pairs: Vec<(u32, u32)> = self.neighbours().into_keys().collect();
        // Seafarers also trade with polities across the water.
        for r in 0..COUNT {
            let a = self.owner[r];
            if a == NONE || self.land.coast[r] <= 0.0 {
                continue;
            }
            let boat = self.cultures[self.polities[a as usize].culture as usize].know.caps.get(Cap::Boat);
            if boat < 3.0 {
                continue;
            }
            for &(n, hops) in &self.land.sea[r] {
                let b = self.owner[n as usize];
                if b != NONE && b != a && (hops as f32) <= boat {
                    pairs.push((a.min(b), a.max(b)));
                }
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        for (a, b) in pairs {
            if self.trading(a, b) || self.at_war(a, b) || !self.polities[a as usize].alive() || !self.polities[b as usize].alive() {
                continue;
            }
            let ca = &self.cultures[self.polities[a as usize].culture as usize].know.caps;
            let cb = &self.cultures[self.polities[b as usize].culture as usize].know.caps;
            let p = 0.006 * (1.0 + 0.5 * (ca.get(Cap::Haul) + cb.get(Cap::Haul)) + (ca.get(Cap::Boat) + cb.get(Cap::Boat)).min(12.0) / 8.0);
            if rng.f64() as f32 >= p {
                continue;
            }
            self.trade.push((a, b));
            self.record(EntryKind::Trade { a, b }, MINOR, None);
        }
    }
}
