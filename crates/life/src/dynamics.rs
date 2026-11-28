//! One year of ecology: plants regrow, herbivores graze, predators hunt,
//! populations grow or shrink with how well fed they are, and some
//! individuals wander into neighbouring regions.
//!
//! Every quantity is "biomass density" in arbitrary units. Feeding uses a
//! saturating curve, eaten = A·D / (A + D) for food available A and demand D,
//! so the result is never more than either, and it stays stable when one is zero.

use crate::Biosphere;
use crate::env::{COUNT, Env};
use crate::species::{MASS_BINS, Species};
// Rust: rayon's prelude adds parallel versions of iterator methods (par_iter_mut, par_chunks_mut, ...), which split the work across CPU cores.
use rayon::prelude::*;

/// Below this density (per unit of land) a population in a region is treated as gone.
pub const EPS: f32 = 1e-4;
/// Above this density (per unit of land) a species counts as present in a region
/// (for ranges and maps). See `Env::present` and `Env::vanish`.
pub const PRESENT: f32 = 2e-3;
/// Below this total biomass the whole species is extinct.
pub const EXTINCT_TOTAL: f32 = 3e-4;
/// Insects, worms and other small fry that aren't simulated as species, as a
/// share of plant biomass. They feed the smallest hunters and insect-eating birds.
const INVERTEBRATES: f32 = 0.1;

// Plant food is split four ways: browse (tree cover) vs graze (open ground),
// each with a share only small animals can use (seeds, shoots, insects).
// Splitting the food lets grazers, browsers and small foragers coexist
// rather than one species outcompeting all the rest.
const POOLS: usize = 4;
const SMALL_SHARE: f32 = 0.2;
const SMALL_KG: f32 = 3.0;
// Meat is costlier to come by than plants, which keeps predators rarer than prey.
const MEAT_COST: f32 = 5.0;
// Shares of plant and prey stock that can be eaten in a year.
const GRAZABLE: f32 = 0.5;
const CATCHABLE: f32 = 0.25;
// Food-times-suitability a population needs just to hold steady; above it, it grows.
const UPKEEP: f32 = 0.35;
// Regions are processed in chunks of this many for parallel passes.
const CHUNK: usize = 256;

/// Per-species numbers that don't change during the year, computed once.
// Rust: a plain struct with no derives; it only lives for the duration of one step().
struct Consts {
    alive: bool,
    /// Plant demand per unit biomass, and how it splits over the four plant pools.
    plant: f32,
    pool_w: [f32; POOLS],
    /// Meat demand per unit biomass.
    meat: f32,
    bin: usize,
    prey_lo: usize,
    prey_hi: usize,
    vul: f32,
    rate: f32,
    /// Foraging skill: 1 for animals, more for the player's people (see `people::FORAGING_SKILL`).
    skill: f32,
}

// Rust: a function taking `&Species` (a shared borrow) and returning a new value; nothing is moved out of the species.
fn consts(s: &Species) -> Consts {
    let t = &s.traits;
    let m = t.metabolism();
    // Forest dwellers browse, open-country animals graze; small ones get the small-fare pools.
    let f = t.forest.clamp(0.0, 1.0);
    let small = t.mass_kg < SMALL_KG;
    // Pools: 0 = graze, 1 = browse, 2 = small graze, 3 = small browse.
    let pool_w = if small { [0.0, 0.0, 1.0 - f, f] } else { [1.0 - f, f, 0.0, 0.0] };
    // Rust: `*range.start()` reads a bound of a RangeInclusive; `*` copies the usize out of the reference.
    let prey = t.prey_bins();
    // The player's people forage better and are hard prey (tools, fire, numbers).
    let (skill, vul) = if s.is_people() {
        (crate::people::FORAGING_SKILL, t.vulnerability() * crate::people::PREDATION)
    } else {
        (1.0, t.vulnerability())
    };
    Consts {
        alive: s.is_alive(),
        plant: (1.0 - t.carnivory) * m,
        pool_w,
        meat: t.carnivory * m * MEAT_COST,
        bin: t.mass_bin(),
        prey_lo: *prey.start(),
        prey_hi: *prey.end(),
        vul,
        rate: t.growth_rate(),
        skill,
    }
}

// Saturating feeding curve: how much of demand `d` is met from stock `a`.
#[inline]
fn eaten(a: f32, d: f32) -> f32 {
    if a <= 0.0 || d <= 0.0 { 0.0 } else { a * d / (a + d) }
}

/// Advances the biosphere by one year.
pub fn step(b: &mut Biosphere) {
    // Rust: splitting `b` into separate borrows of its fields (env, plants, species) lets us read one while mutating another. Borrowing `b` as a whole twice would be rejected.
    let env: &Env = &b.env;
    let plants = &mut b.plants;
    let species = &mut b.species;
    // Rust: `.iter().map(consts).collect()` passes each &Species to the `consts` function by name.
    let k: Vec<Consts> = species.iter().map(consts).collect();
    // Land cleared for fields and towns holds fewer wild plants.
    let cleared = &b.cleared;

    // --- 1. Plants regrow toward capacity (with a little seeding so bare ground recovers) ---
    // Rust: zip pairs two iterators element by element; par_iter_mut runs this across threads.
    // Rust: enumerate() adds the region index, needed to look up how much of it is cleared.
    plants.par_iter_mut().zip(env.capacity.par_iter()).enumerate().for_each(|(r, (p, &cap))| {
        // Rust: `.get(r).map_or(1.0, ..)` copes with an empty `cleared` (no civilisation yet).
        let cap = cap * cleared.get(r).map_or(1.0, |c| 1.0 - c.clamp(0.0, 0.95));
        if cap <= 0.0 {
            *p = 0.0;
            return;
        }
        let room = (1.0 - *p / cap).max(0.0);
        *p = (*p + 0.6 * *p * room + 0.02 * cap * room).min(cap);
    });

    // --- 2. Totals per region: plant demand per pool, and prey biomass per size class ---
    // demand[r*POOLS+k] = Σ demand on pool k; weighted[..] = same, weighted by suitability
    // (well-adapted animals forage better); prey[r*MASS_BINS+b] = biomass in size class b.
    let mut demand = vec![0.0f32; COUNT * POOLS];
    let mut weighted = vec![0.0f32; COUNT * POOLS];
    let mut prey = vec![0.0f32; COUNT * MASS_BINS];
    // Rust: par_chunks_mut gives each thread its own non-overlapping slice to write, so no locking is needed; zip lines up the matching chunks of all three arrays.
    demand
        .par_chunks_mut(CHUNK * POOLS)
        .zip(weighted.par_chunks_mut(CHUNK * POOLS))
        .zip(prey.par_chunks_mut(CHUNK * MASS_BINS))
        .enumerate()
        // Rust: the closure's argument is a nested tuple matching how zip built it: ((a, b), c) paired with the chunk number.
        .for_each(|(ci, ((dem, wei), pr))| {
            let r0 = ci * CHUNK;
            // Rust: `species.iter().zip(&k)` walks species and their constants together; `&k` iterates by reference.
            for (s, c) in species.iter().zip(&k) {
                if !c.alive {
                    continue;
                }
                for j in 0..CHUNK {
                    let p = s.pop[r0 + j];
                    if p <= 0.0 {
                        continue;
                    }
                    // Skilled foragers count for more when the food is shared out.
                    let su = s.suit[r0 + j] * c.skill;
                    if c.plant > 0.0 {
                        for q in 0..POOLS {
                            let d = p * c.plant * c.pool_w[q];
                            dem[j * POOLS + q] += d;
                            wei[j * POOLS + q] += d * su;
                        }
                    }
                    pr[j * MASS_BINS + c.bin] += p * c.vul;
                }
            }
        });

    // --- 3. Grazing: each pool is eaten down; record the food per unit of weighted demand ---
    // plant_ratio[r*POOLS+k] × suitability = fraction of a forager's plant demand met.
    let mut plant_ratio = vec![0.0f32; COUNT * POOLS];
    plant_ratio.par_chunks_mut(POOLS).zip(plants.par_iter_mut()).enumerate().for_each(|(r, (ratio, p))| {
        let cover = env.cover[r];
        // Stock in each pool: open/forest split by tree cover, then a small-fare share.
        let shares = [
            (1.0 - cover) * (1.0 - SMALL_SHARE),
            cover * (1.0 - SMALL_SHARE),
            (1.0 - cover) * SMALL_SHARE,
            cover * SMALL_SHARE,
        ];
        let mut total = 0.0;
        for q in 0..POOLS {
            let i = r * POOLS + q;
            let e = eaten(*p * GRAZABLE * shares[q], demand[i]);
            total += e;
            if weighted[i] > 0.0 {
                ratio[q] = e / weighted[i];
            }
        }
        *p = (*p - total).max(0.0);
    });

    // Invertebrates join the smallest size class.
    for r in 0..COUNT {
        prey[r * MASS_BINS] += INVERTEBRATES * plants[r];
    }

    // --- 4. Hunting demand per size class: each predator spreads its demand over the
    // size classes it hunts, in proportion to how much prey is in each ---
    let mut hunt = vec![0.0f32; COUNT * MASS_BINS];
    hunt.par_chunks_mut(CHUNK * MASS_BINS).enumerate().for_each(|(ci, hu)| {
        let r0 = ci * CHUNK;
        for (s, c) in species.iter().zip(&k) {
            if !c.alive || c.meat <= 0.0 {
                continue;
            }
            for j in 0..CHUNK {
                let p = s.pop[r0 + j];
                if p <= 0.0 {
                    continue;
                }
                let base = (r0 + j) * MASS_BINS;
                // Rust: summing a slice range with .iter().sum(); the type annotation tells sum() to produce an f32.
                let avail: f32 = prey[base + c.prey_lo..=base + c.prey_hi].iter().sum();
                if avail <= 0.0 {
                    continue;
                }
                let d = p * c.meat;
                for bin in c.prey_lo..=c.prey_hi {
                    hu[j * MASS_BINS + bin] += d * prey[base + bin] / avail;
                }
            }
        }
    });
    // Per size class: fraction of prey taken, and fraction of hunters' demand met.
    let mut taken = vec![0.0f32; COUNT * MASS_BINS];
    let mut fed = vec![0.0f32; COUNT * MASS_BINS];
    // Rust: plain (sequential) iterator over three Vecs at once with nested zips.
    for ((t, f), i) in taken.iter_mut().zip(fed.iter_mut()).zip(0..COUNT * MASS_BINS) {
        let e = eaten(prey[i] * CATCHABLE, hunt[i]);
        if prey[i] > 0.0 {
            *t = e / prey[i];
        }
        if hunt[i] > 0.0 {
            *f = e / hunt[i];
        }
    }

    // --- 5. Each species grows or shrinks, then disperses (in parallel, one species per task) ---
    // Rust: par_iter_mut().zip(&k) hands each thread a &mut Species with its read-only &Consts; species never touch each other here, so this is safe without locks.
    species.par_iter_mut().zip(&k).for_each(|(s, c)| {
        // A managed population (the player's people once civilisation runs) is set from outside.
        if !c.alive || s.managed {
            return;
        }
        // Rust: destructuring borrows: `let Species { pop, suit, .. } = s;` gives separate &mut to the pop and suit fields, so the closure below can read suit while writing pop.
        let Species { pop, suit, traits, .. } = s;
        for r in 0..COUNT {
            let p = pop[r];
            if p <= 0.0 {
                continue;
            }
            let su = suit[r];
            // Plant part of the diet: share of demand met, averaged over this species' pools
            // (the same skill-weighted share that was set aside for it above).
            let mut sat_plant = 0.0;
            for q in 0..POOLS {
                sat_plant += c.pool_w[q] * (plant_ratio[r * POOLS + q] * su * c.skill).min(1.0);
            }
            // Meat part: weighted by how the hunt was spread across size classes.
            let mut sat_meat = 0.0;
            if c.meat > 0.0 {
                let base = r * MASS_BINS;
                let avail: f32 = prey[base + c.prey_lo..=base + c.prey_hi].iter().sum();
                if avail > 0.0 {
                    for bin in c.prey_lo..=c.prey_hi {
                        sat_meat += prey[base + bin] / avail * fed[base + bin];
                    }
                }
            }
            let cv = traits.carnivory;
            let sat = (1.0 - cv) * sat_plant + cv * sat_meat;
            // Well fed in a fitting climate → growth; hungry or out of place → decline.
            let net = (c.rate * (sat * su - UPKEEP)).clamp(-0.6, 0.6);
            // Losses to predators come off afterwards.
            let after = p * (1.0 + net) - p * c.vul * taken[r * MASS_BINS + c.bin];
            // Rust: is_finite() is false for NaN and infinity; a guard so one bad number can't spread.
            pop[r] = if after.is_finite() && after > env.vanish[r] { after } else { 0.0 };
        }
        disperse(env, traits.flight, traits.dispersal(), pop, suit);
    });

    // --- 6. Totals, ranges and extinctions ---
    let year = b.year;
    for s in b.species.iter_mut().filter(|s| s.is_alive()) {
        let (mut total, mut range) = (0.0f32, 0u32);
        for r in 0..COUNT {
            let p = s.pop[r];
            total += p * env.area[r];
            if p > env.present[r] {
                range += 1;
            }
        }
        s.total = total;
        s.range = range;
        if total < EXTINCT_TOTAL {
            // Blame the player if they smote it in the last few years.
            // Rust: is_some_and runs the closure on the value inside Some, and is false for None.
            let cause = if s.smitten.is_some_and(|y| year.saturating_sub(y) < 10) {
                crate::Extinction::Smitten
            } else {
                crate::Extinction::Natural
            };
            s.extinct = Some((year, cause));
            // Free the memory; extinct species keep their record but no population map.
            // Rust: assigning a new empty Vec drops (frees) the old one.
            s.pop = Vec::new();
            s.suit = Vec::new();
            b.events.push(crate::Event { year, kind: crate::EventKind::Extinction { species: s.id, cause } });
        }
    }
}

/// Moves a share of each region's population into reachable neighbours,
/// favouring the ones that suit the species better.
// Rust: `&mut [f32]` and `&[f32]` are slices: borrowed views of the Vecs' contents.
fn disperse(env: &Env, flight: bool, rate: f32, pop: &mut [f32], suit: &[f32]) {
    // Rust: to_vec() copies the slice into a new Vec: arrivals are added to a copy so movers aren't moved twice in one year.
    let mut next = pop.to_vec();
    // Neighbour list reused across regions to avoid allocating each time.
    let mut nb: Vec<usize> = Vec::with_capacity(24);
    for r in 0..COUNT {
        let p = pop[r];
        if p <= env.present[r] * 0.5 {
            continue;
        }
        nb.clear();
        // Rust: the closure `|n| nb.push(n)` captures `nb` mutably for the duration of the call.
        if flight {
            env.for_flight_links(r, |n| nb.push(n));
        } else {
            env.for_walk_links(r, |n| nb.push(n));
        }
        if nb.is_empty() {
            continue;
        }
        // Content animals stay put; out-of-place ones leave more readily.
        let leaving = p * rate * (1.0 - 0.6 * suit[r]);
        let wsum: f32 = nb.iter().map(|&n| suit[n] + 0.02).sum();
        next[r] -= leaving;
        for &n in &nb {
            next[n] += leaving * (suit[n] + 0.02) / wsum;
        }
    }
    // Copy back, dropping specks too thin to matter.
    // Rust: zip three iterators: current value, next value, and the region's threshold.
    for ((p, n), &v) in pop.iter_mut().zip(next).zip(&env.vanish) {
        *p = if n > v { n } else { 0.0 };
    }
}
