//! Evolution, checked every few decades:
//!
//! - **Adaptation**: each species' climate and habitat preferences drift toward
//!   the conditions where most of it actually lives.
//! - **Allopatric speciation**: a population cut off from the rest of its
//!   species (on an island, across a new strait) eventually becomes a new species.
//! - **Parapatric speciation**: a species stretched across very different
//!   climates splits, with the population at one extreme going its own way.
//! - **Niche shifts**: occasionally a daughter species changes size or diet
//!   and competes with its parent on the same ground.

use crate::env::{COUNT, Env};
use crate::species::{Species, Traits};
use crate::{Biosphere, Event, EventKind, naming};
use std::collections::{HashSet, VecDeque};
use worldgen::rng::Rng;

/// Years between evolution checks.
pub const EVERY: u64 = 20;
/// No new species once this many are alive (keeps the simulation fast).
pub const MAX_LIVING: usize = 360;

/// A normally distributed random number (mean 0, standard deviation 1).
pub fn normal(rng: &mut Rng) -> f32 {
    // Box–Muller transform: two uniform numbers → one Gaussian one.
    // Rust: `1.0 - rng.f64()` is in (0, 1], so ln() never sees zero.
    let u1 = 1.0 - rng.f64();
    let u2 = rng.f64();
    ((-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()) as f32
}

/// How a daughter came about; decides how much its traits change.
// Rust: a field-less enum used as a tag; Copy lets it be passed around by value.
#[derive(Clone, Copy, PartialEq)]
enum Split {
    Isolated,
    Climate,
    Niche,
}

/// Runs adaptation and speciation for every living species.
pub fn evolve(b: &mut Biosphere) {
    let year = b.year;
    // Rust: collect ids first, because the loop below pushes new species into b.species, which would invalidate an iterator over it.
    let ids: Vec<u32> = b.species.iter().filter(|s| s.is_alive()).map(|s| s.id).collect();
    let mut living = ids.len();
    for id in ids {
        // Deterministic per (world seed, year, species).
        let mut rng = Rng::derive(b.seed ^ 0x11FE, year.wrapping_mul(1_000_003) ^ id as u64);
        // Rust: indexing with `as usize` because ids are u32 but Vec indices are usize.
        let s = &mut b.species[id as usize];
        // Once civilisation runs the people (`managed`), each of their cultures adapts to its
        // own lands instead (civ's `Culture::climate`), so the species as a whole stops drifting:
        // otherwise frontier bands in the cold would change the bodies of farmers far away.
        if !s.managed {
            adapt(&b.env, s);
        }
        // The player's people adapt but never split: separated bands stay one people
        // (Milestone 4 makes them separate cultures instead).
        if living >= MAX_LIVING || s.is_people() {
            continue;
        }
        // Rust: `if let Some((regions, how)) = ...` destructures the returned tuple only when a split was chosen.
        if let Some((regions, how)) = choose_split(&b.env, s, &mut rng) {
            let child = speciate(b, id, &regions, how, &mut rng);
            b.events.push(Event { year, kind: EventKind::Speciation { parent: id, child } });
            living += 1;
        }
    }
}

// Nudge climate and habitat preferences toward the population-weighted mean.
fn adapt(env: &Env, s: &mut Species) {
    let (mut w, mut t, mut m, mut f) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for r in 0..COUNT {
        let p = s.pop[r];
        if p > env.present[r] {
            w += p;
            t += p * env.temp[r];
            m += p * env.moist[r];
            f += p * env.cover[r];
        }
    }
    if w <= 0.0 {
        return;
    }
    // Rust: `let tr = &mut s.traits;` is a mutable reborrow of one field; it ends before refresh_suit borrows all of `s`.
    let tr = &mut s.traits;
    tr.temp_opt += 0.08 * (t / w - tr.temp_opt);
    tr.moist_opt += 0.05 * (m / w - tr.moist_opt);
    tr.forest += 0.05 * (f / w - tr.forest);
    s.refresh_suit(env);
}

/// Groups the regions where `s` is present into connected pieces (walkers
/// connect over land links, fliers within a two-region hop). Biggest first.
pub fn components(env: &Env, s: &Species) -> Vec<Vec<usize>> {
    let mut seen = vec![false; COUNT];
    let mut out: Vec<Vec<usize>> = Vec::new();
    // Rust: VecDeque is a double-ended queue, the usual choice for breadth-first search.
    let mut queue = VecDeque::new();
    for start in 0..COUNT {
        if seen[start] || s.pop[start] <= env.present[start] {
            continue;
        }
        let mut comp = Vec::new();
        seen[start] = true;
        queue.push_back(start);
        // Rust: `while let Some(r) = queue.pop_front()` keeps looping until the queue is empty (pop_front returns None).
        while let Some(r) = queue.pop_front() {
            comp.push(r);
            // Rust: a closure that pushes unvisited, occupied neighbours; it captures seen, queue and s.
            let mut visit = |n: usize| {
                if !seen[n] && s.pop[n] > env.present[n] {
                    seen[n] = true;
                    queue.push_back(n);
                }
            };
            if s.traits.flight {
                env.for_flight_links(r, &mut visit);
            } else {
                env.for_walk_links(r, &mut visit);
            }
        }
        out.push(comp);
    }
    // Rust: sort_by_key with Reverse sorts descending (biggest piece first).
    out.sort_by_key(|c| std::cmp::Reverse(c.len()));
    out
}

// Decide whether `s` splits this check, and which regions go to the daughter.
fn choose_split(env: &Env, s: &Species, rng: &mut Rng) -> Option<(Vec<usize>, Split)> {
    // Isolated pieces: each non-main piece with enough animals may become a new species.
    let comps = components(env, s);
    // Rust: `comps.iter().skip(1)` walks every piece but the biggest.
    for c in comps.iter().skip(1) {
        let pop: f32 = c.iter().map(|&r| s.pop[r] * env.area[r]).sum();
        // Tiny fringes just die out or rejoin; ~12% chance per check otherwise (≈ 170 years isolated).
        if pop > 0.02 * s.total && pop > 0.01 && rng.f64() < 0.12 {
            // Rust: `c.clone()` copies the Vec<usize> since we only borrowed it from `comps`.
            return Some((c.clone(), Split::Isolated));
        }
    }
    // Too few regions to split by climate or niche.
    if s.range < 8 {
        return None;
    }
    // Climate split: when the range spans much more climate than the species tolerates.
    let present: Vec<usize> = (0..COUNT).filter(|&r| s.pop[r] > env.present[r]).collect();
    let (mut w, mut mean) = (0.0f32, 0.0f32);
    for &r in &present {
        w += s.pop[r];
        mean += s.pop[r] * env.temp[r];
    }
    mean /= w;
    let var: f32 = present.iter().map(|&r| s.pop[r] * (env.temp[r] - mean).powi(2)).sum::<f32>() / w;
    let sd = var.sqrt();
    if sd > 0.7 * s.traits.temp_tol && rng.f64() < 0.08 {
        // The colder or warmer fringe (beyond one standard deviation), whichever holds more animals.
        let cold: Vec<usize> = present.iter().copied().filter(|&r| env.temp[r] < mean - sd).collect();
        let warm: Vec<usize> = present.iter().copied().filter(|&r| env.temp[r] > mean + sd).collect();
        let weight = |v: &[usize]| -> f32 { v.iter().map(|&r| s.pop[r]).sum() };
        let side = if weight(&cold) > weight(&warm) { cold } else { warm };
        if side.len() >= 3 {
            return Some((side, Split::Climate));
        }
    }
    // Niche shift: a patch of the range (grown out from a random spot) branches off.
    if rng.f64() < 0.02 {
        let start = present[rng.below(present.len())];
        let want = (present.len() / 3).max(3);
        return Some((patch(env, s, start, want), Split::Niche));
    }
    None
}

// Up to `want` occupied regions, grown breadth-first from `start`.
fn patch(env: &Env, s: &Species, start: usize, want: usize) -> Vec<usize> {
    // Rust: HashSet gives fast "have I seen this?" checks.
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    let mut out = Vec::new();
    while let Some(r) = queue.pop_front() {
        out.push(r);
        if out.len() >= want {
            break;
        }
        // Rust: `seen.insert(n)` returns true only for a region not seen before, so it doubles as the visited check.
        let mut visit = |n: usize| {
            if s.pop[n] > env.present[n] && seen.insert(n) {
                queue.push_back(n);
            }
        };
        if s.traits.flight {
            env.for_flight_links(r, &mut visit);
        } else {
            env.for_walk_links(r, &mut visit);
        }
    }
    out
}

/// Creates a daughter of `parent` living in `regions`; returns its id.
fn speciate(b: &mut Biosphere, parent: u32, regions: &[usize], how: Split, rng: &mut Rng) -> u32 {
    let id = b.species.len() as u32;
    // Rust: `&b.species[..]` borrows immutably just long enough to copy the fields we need; the borrow ends before b is mutated below.
    let (ptraits, pgenus) = {
        let p = &b.species[parent as usize];
        (p.traits, p.genus.clone())
    };
    // Local conditions in the daughter's regions, weighted by population.
    let (mut w, mut t, mut m, mut f) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &r in regions {
        let p = b.species[parent as usize].pop[r];
        w += p;
        t += p * b.env.temp[r];
        m += p * b.env.moist[r];
        f += p * b.env.cover[r];
    }
    let w = w.max(1e-9);
    let local = (t / w, m / w, f / w);
    let traits = mutate(&ptraits, local, how, rng);

    // Names: relatives usually share a genus, but a big change in body plan earns a new one.
    let mut used: HashSet<String> = b.species.iter().map(|s| s.name.clone()).collect();
    let big_change = traits.flight != ptraits.flight || (traits.mass_kg / ptraits.mass_kg).log10().abs() > 0.5;
    let genus = if big_change || rng.f64() < 0.2 { naming::genus(rng, &traits) } else { pgenus };
    let name = naming::common_name(rng, &traits, &mut used);
    let epithet = naming::epithet(rng);
    let origin = b.place_name(regions[0]);

    // Move the population over: all of it for a split-off group, half for a niche shift.
    let share = if how == Split::Niche { 0.5 } else { 1.0 };
    let mut pop = vec![0.0f32; COUNT];
    // Rust: a mutable borrow of the parent's population, scoped to this block.
    {
        let ppop = &mut b.species[parent as usize].pop;
        for &r in regions {
            pop[r] = ppop[r] * share;
            ppop[r] -= pop[r];
        }
    }
    let mut child = Species {
        id,
        name,
        custom_name: false,
        genus,
        epithet,
        traits,
        parent: Some(parent),
        children: Vec::new(),
        born: b.year,
        origin,
        extinct: None,
        smitten: None,
        pop,
        total: 0.0,
        range: regions.len() as u32,
        suit: Vec::new(),
        people: None,
        managed: false,
    };
    child.refresh_suit(&b.env);
    b.species[parent as usize].children.push(id);
    b.species.push(child);
    id
}

/// A daughter's traits: the parent's, pulled toward local conditions, plus random change.
fn mutate(p: &Traits, local: (f32, f32, f32), how: Split, rng: &mut Rng) -> Traits {
    // Niche shifts change body and diet a lot; isolated groups drift moderately.
    let k = match how {
        Split::Isolated => 1.0,
        Split::Climate => 0.6,
        Split::Niche => 2.2,
    };
    // Rust: `let mut t = *p;` copies the Traits (it's Copy) so the parent's stay untouched.
    let mut t = *p;
    t.mass_kg = (p.mass_kg * (normal(rng) * 0.2 * k).exp()).clamp(0.01, 12_000.0);
    t.carnivory = (p.carnivory + normal(rng) * 0.07 * k).clamp(0.0, 1.0);
    // Climate preferences move halfway to where the daughter lives, plus noise.
    t.temp_opt = p.temp_opt + 0.5 * (local.0 - p.temp_opt) + normal(rng);
    t.temp_tol = (p.temp_tol * (normal(rng) * 0.1).exp()).clamp(2.5, 14.0);
    t.moist_opt = (p.moist_opt + 0.5 * (local.1 - p.moist_opt) + normal(rng) * 0.03).clamp(0.0, 1.0);
    t.moist_tol = (p.moist_tol * (normal(rng) * 0.1).exp()).clamp(0.08, 0.45);
    t.forest = (p.forest + 0.4 * (local.2 - p.forest) + normal(rng) * 0.08 * k).clamp(0.0, 1.0);
    t.sociality = (p.sociality + normal(rng) * 0.08 * k).clamp(0.0, 1.0);
    t.temperament = (p.temperament + normal(rng) * 0.08 * k).clamp(0.0, 1.0);
    // Rust: `.map(|c| ...)` on an array returns a new array of the same length.
    t.color = p.color.map(|c| (c as f32 + normal(rng) * 14.0).clamp(0.0, 255.0) as u8);
    // Rare body-plan changes: small walkers may take to the air; fliers (especially on islands) may lose it.
    if !p.flight && t.mass_kg < 3.0 && rng.f64() < 0.03 * k as f64 {
        t.flight = true;
    } else if p.flight && rng.f64() < 0.02 * k as f64 {
        t.flight = false;
        t.mass_kg *= 2.0;
    }
    if t.flight {
        // Flying caps body size.
        t.mass_kg = t.mass_kg.min(15.0);
    }
    t
}
