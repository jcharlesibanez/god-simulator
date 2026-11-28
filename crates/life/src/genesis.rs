//! The founding fauna of a new world. Each continent and island gets its own
//! founders, adapted to spots on that landmass, so separate continents start
//! with unrelated animals and evolve apart.

use crate::env::{COUNT, Env};
use crate::evolution::normal;
use crate::species::{Species, Traits};
use crate::{Biosphere, naming};
use std::collections::{BTreeMap, HashSet, VecDeque};
use worldgen::rng::Rng;
use worldgen::{NO_FEATURE, World};

/// Years simulated before the player first sees the world, so populations
/// have settled into their ranges and a few new species have already formed.
pub const PREHISTORY_YEARS: u64 = 300;
/// Year of prehistory when hunters and omnivores are introduced.
const HUNTERS_ARRIVE: u64 = 60;

// The broad kinds of founder, chosen at random with these weights.
#[derive(Clone, Copy)]
enum Role {
    Grazer,
    Omnivore,
    Hunter,
    Flier,
}

/// Creates the founders, then runs prehistory. `progress(stage, fraction)` as in world generation.
// Rust: `&mut dyn FnMut(&str, f32)` is a borrowed closure called through dynamic dispatch, so any caller's closure type works.
pub fn genesis(world: &World, progress: &mut dyn FnMut(&str, f32)) -> Biosphere {
    genesis_with(world, PREHISTORY_YEARS, progress)
}

/// Like [`genesis`] with a chosen length of prehistory (0 shows the raw founders; for tuning).
pub fn genesis_with(world: &World, prehistory: u64, progress: &mut dyn FnMut(&str, f32)) -> Biosphere {
    progress("Seeding life", 0.0);
    let mut b = Biosphere::empty(world.params.seed);
    b.refresh_env(world);
    // Plants start near their capacity.
    // Rust: iter().map(..).collect() turns capacities into starting plant biomass.
    b.plants = b.env.capacity.iter().map(|c| c * 0.8).collect();

    // Regions grouped by landmass. BTreeMap keeps keys sorted, so the order (and the world) is the same every run.
    // Rust: BTreeMap is an ordered map (a balanced tree); a HashMap's iteration order would vary between runs.
    let mut by_land: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for r in 0..COUNT {
        let lm = b.env.landmass[r];
        if lm != NO_FEATURE && b.env.capacity[r] > 0.0 {
            // Rust: entry().or_default() gets the Vec for this key, inserting an empty one first if it's missing.
            by_land.entry(lm).or_default().push(r);
        }
    }
    let mut rng = Rng::derive(world.params.seed, 0x11FE_5EED);
    let mut used: HashSet<String> = HashSet::new();
    // Plant-eaters and birds arrive first; hunters and omnivores are held back
    // until there is prey to hunt (otherwise they starve before it spreads).
    let mut later: Vec<(u32, Role)> = Vec::new();
    // Rust: iterating `&by_land` borrows the map; each item is (&key, &value), and `&lm` in the pattern copies the key out.
    for (&lm, regions) in &by_land {
        // Bigger landmasses get more founders: 6 on a one-region island up to 40 on a big continent.
        let n = (3.0 + 2.5 * (regions.len() as f32).sqrt()).round().min(40.0) as usize;
        for _ in 0..n {
            let role = match rng.f64() {
                x if x < 0.42 => Role::Grazer,
                x if x < 0.57 => Role::Omnivore,
                x if x < 0.78 => Role::Hunter,
                _ => Role::Flier,
            };
            match role {
                Role::Grazer | Role::Flier => {
                    // A home spot anywhere on the landmass, leaning gently toward productive land
                    // (the square root flattens the preference, so cold and dry lands get founders too).
                    let home = pick_weighted(&mut rng, regions, |r| b.env.capacity[r].sqrt() + 0.1);
                    found(&mut b, &mut rng, &mut used, lm, home, role);
                }
                // Rust: `_` matches the remaining variants (Omnivore and Hunter).
                _ => later.push((lm, role)),
            }
        }
    }

    // Prehistory, part one: plant-eaters spread and settle.
    let settle = HUNTERS_ARRIVE.min(prehistory);
    // Rust: a closure stored in a variable, so both prehistory loops report progress the same way. It takes `progress` as an argument instead of capturing it, so the loops can still lend `progress` out.
    let report = |y: u64, progress: &mut dyn FnMut(&str, f32)| {
        if y.is_multiple_of(10) {
            progress("Evolving early life", y as f32 / prehistory.max(1) as f32);
        }
    };
    for y in 0..settle {
        report(y, progress);
        b.tick();
    }
    // Hunters and omnivores settle where animals (their future prey) are most plentiful.
    for (lm, role) in later {
        // Rust: indexing a BTreeMap with `[&key]` returns the value (and panics if the key is missing; it can't be here).
        let regions = &by_land[&lm];
        let home = pick_weighted(&mut rng, regions, |r| b.living().map(|s| s.pop[r]).sum::<f32>() + 0.001);
        found(&mut b, &mut rng, &mut used, lm, home, role);
    }
    // Part two: the full ecosystem runs (and a few species split).
    for y in settle..prehistory {
        report(y, progress);
        b.tick();
    }
    // Prehistory doesn't count: the player's history starts at year 0.
    b.year = 0;
    for s in &mut b.species {
        s.born = 0;
        // Rust: `if let Some((y, _)) = &mut s.extinct` binds y as &mut u64 so we can reset it in place.
        if let Some((y, _)) = &mut s.extinct {
            *y = 0;
        }
    }
    for e in &mut b.events {
        e.year = 0;
    }
    b
}

/// Adds one founder species living around region `home` on landmass `lm`.
fn found(b: &mut Biosphere, rng: &mut Rng, used: &mut HashSet<String>, lm: u32, home: usize, role: Role) {
    let traits = founder_traits(rng, &b.env, home, role);
    let mut s = Species {
        id: b.species.len() as u32,
        name: naming::common_name(rng, &traits, used),
        custom_name: false,
        genus: naming::genus(rng, &traits),
        epithet: naming::epithet(rng),
        traits,
        parent: None,
        children: Vec::new(),
        born: 0,
        origin: b.place_name(home),
        extinct: None,
        smitten: None,
        pop: vec![0.0; COUNT],
        total: 0.0,
        range: 0,
        suit: Vec::new(),
        people: None,
        managed: false,
    };
    s.refresh_suit(&b.env);
    seed_population(&b.env, &mut s, home, lm);
    b.species.push(s);
}

// Random element of `items`, chosen with probability proportional to `weight`.
// Rust: `impl Fn(usize) -> f32` is any closure taking a region and returning its weight; Fn (unlike FnMut) only reads what it captured.
fn pick_weighted(rng: &mut Rng, items: &[usize], weight: impl Fn(usize) -> f32) -> usize {
    let total: f32 = items.iter().map(|&r| weight(r)).sum();
    let mut x = rng.f64() as f32 * total;
    for &r in items {
        x -= weight(r);
        if x <= 0.0 {
            return r;
        }
    }
    // Rust: `items[items.len() - 1]` (the last item) covers rounding error; `*items.last().unwrap()` would do the same.
    items[items.len() - 1]
}

// Traits for a founder living around region `home`.
fn founder_traits(rng: &mut Rng, env: &Env, home: usize, role: Role) -> Traits {
    // Log-uniform body mass: every order of magnitude in the range is equally likely.
    // Rust: a closure that captures `rng` mutably; it must be declared `let mut` because calling it mutates the captured state.
    let mut log_mass = |lo: f64, hi: f64| 10f64.powf(rng.range(lo.log10(), hi.log10())) as f32;
    let (mass, carnivory, flight) = match role {
        Role::Grazer => (log_mass(0.03, 4000.0), 0.0, false),
        Role::Omnivore => (log_mass(0.05, 250.0), 0.5, false),
        Role::Hunter => (log_mass(0.1, 350.0), 0.9, false),
        Role::Flier => (log_mass(0.01, 8.0), 0.0, true),
    };
    let carnivory = match role {
        // Fliers get any diet, from seed-eaters to hawks.
        Role::Flier => rng.f64() as f32,
        _ => (carnivory + normal(rng) * 0.08).clamp(0.0, 1.0),
    };
    let t = env.temp[home];
    let m = env.moist[home];
    let cover = env.cover[home];
    // Coat colour suggested by surroundings: sand in deserts, pale in the cold, dark in forests.
    let base: [f32; 3] = if t < -3.0 {
        [225.0, 225.0, 220.0]
    } else if m < 0.2 {
        [196.0, 160.0, 105.0]
    } else if cover > 0.6 {
        [90.0, 70.0, 50.0]
    } else {
        [150.0, 120.0, 80.0]
    };
    // Fliers are more colourful.
    let spread = if flight { 70.0 } else { 30.0 };
    let color = base.map(|c| (c + normal(rng) * spread).clamp(0.0, 255.0) as u8);
    Traits {
        mass_kg: mass,
        carnivory,
        temp_opt: t + normal(rng) * 2.0,
        temp_tol: rng.range(4.0, 9.0) as f32,
        moist_opt: (m + normal(rng) * 0.05).clamp(0.0, 1.0),
        moist_tol: rng.range(0.12, 0.3) as f32,
        forest: (cover + normal(rng) * 0.15).clamp(0.0, 1.0),
        flight,
        // Big plant-eaters tend to herd; hunters are more often solitary.
        sociality: match role {
            Role::Grazer => (0.3 + 0.12 * (mass + 1.0).log10() + normal(rng) * 0.15).clamp(0.0, 1.0),
            Role::Hunter => (0.25 + normal(rng) * 0.2).clamp(0.0, 1.0),
            _ => rng.f64() as f32,
        },
        temperament: match role {
            Role::Hunter => (0.7 + normal(rng) * 0.15).clamp(0.0, 1.0),
            _ => rng.f64() as f32,
        },
        color,
    }
}

// Spread a founder's starting population around its home, within its own landmass.
fn seed_population(env: &Env, s: &mut Species, home: usize, landmass: u32) {
    let mut queue = VecDeque::from([(home, 0u32)]);
    let mut seen = HashSet::from([home]);
    // Rust: `while let Some((r, d))` destructures each (region, distance) tuple as it's popped.
    while let Some((r, d)) = queue.pop_front() {
        // A starting density in proportion to what the land can feed.
        if s.suit[r] > 0.2 || r == home {
            s.pop[r] = 0.3 * env.capacity[r] * s.suit[r].max(0.3);
        }
        if d >= 4 {
            continue;
        }
        env.for_walk_links(r, |n| {
            if env.landmass[n] == landmass && seen.insert(n) {
                queue.push_back((n, d + 1));
            }
        });
    }
}
