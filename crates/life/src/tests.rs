// Rust: tests.rs is a child module of lib.rs (declared with #[cfg(test)], so it's only compiled for `cargo test`); `super::*` imports everything from lib.rs.
use super::*;
use std::collections::VecDeque;
use worldgen::{WorldParams, WorldSize};

// A small world plus its life, for fast tests.
fn planet(seed: u64) -> (World, Biosphere) {
    let w = worldgen::generate(&WorldParams { seed, size: WorldSize::Small, ..Default::default() });
    // Rust: `&mut |_, _| {}` is a do-nothing progress callback.
    let b = Biosphere::generate(&w, &mut |_, _| {});
    (w, b)
}

#[test]
fn deterministic() {
    let (_, a) = planet(5);
    let (_, b) = planet(5);
    assert_eq!(a.species.len(), b.species.len());
    // Rust: zip two iterators to compare species pairwise.
    for (x, y) in a.species.iter().zip(&b.species) {
        assert_eq!(x.name, y.name);
        assert_eq!(x.total.to_bits(), y.total.to_bits(), "{} differs", x.name);
    }
}

#[test]
fn life_persists_and_stays_finite() {
    let (_, mut b) = planet(7);
    for _ in 0..400 {
        b.tick();
    }
    let living = b.living().count();
    // Rust: assert! with a message formats extra context on failure.
    assert!(living >= 20, "only {living} species alive after 400 years");
    for s in b.living() {
        assert!(s.pop.iter().all(|p| p.is_finite() && *p >= 0.0), "{} has bad numbers", s.name);
    }
    assert!(b.plants.iter().all(|p| p.is_finite() && *p >= 0.0));
    // Herbivores, omnivores and carnivores should all still exist.
    for d in [Diet::Herbivore, Diet::Omnivore, Diet::Carnivore] {
        assert!(b.living().any(|s| s.traits.diet() == d), "no living {d:?}");
    }
}

#[test]
fn species_evolve() {
    let (_, mut b) = planet(11);
    for _ in 0..400 {
        b.tick();
    }
    let born = b.species.iter().filter(|s| s.parent.is_some()).count();
    assert!(born >= 5, "only {born} new species in prehistory + 400 years");
}

// Walking founders can't cross open sea: every region they occupy is reachable over land links from every other.
#[test]
fn walkers_stay_on_their_land() {
    let (_, mut b) = planet(3);
    for _ in 0..200 {
        b.tick();
    }
    // Label land regions by walk-connected component.
    let mut comp = vec![u32::MAX; env::COUNT];
    let mut next = 0;
    for start in 0..env::COUNT {
        if comp[start] != u32::MAX || b.env.land[start] <= 0.0 {
            continue;
        }
        comp[start] = next;
        let mut q = VecDeque::from([start]);
        while let Some(r) = q.pop_front() {
            b.env.for_walk_links(r, |n| {
                if comp[n] == u32::MAX {
                    comp[n] = next;
                    q.push_back(n);
                }
            });
        }
        next += 1;
    }
    // Check whole walker lineages: a walker whose ancestors all walked.
    let walked_always = |s: &Species| {
        let mut cur = Some(s.id);
        while let Some(id) = cur {
            let a = &b.species[id as usize];
            if a.traits.flight {
                return false;
            }
            cur = a.parent;
        }
        true
    };
    // Rust: iterate living species roots (founders) only; their descendants may have flown.
    for s in b.living().filter(|s| s.parent.is_none() && walked_always(s)) {
        let comps: std::collections::HashSet<u32> =
            (0..env::COUNT).filter(|&r| s.pop[r] > 0.0).map(|r| comp[r]).collect();
        assert!(comps.len() <= 1, "{} spans {} separate landmasses", s.name, comps.len());
    }
}

#[test]
fn smite_and_save_roundtrip() {
    let (w, mut b) = planet(9);
    let victim = b.living().max_by(|a, c| a.total.total_cmp(&c.total)).unwrap().id;
    b.exterminate(victim);
    assert!(!b.species[victim as usize].is_alive());
    // Area smite at the densest spot of another species reduces it.
    let other = b.living().max_by(|a, c| a.range.cmp(&c.range)).unwrap().id;
    let r = b.species[other as usize].densest_region().unwrap();
    let (rx, ry) = env::rxy(r);
    let c = b.env.cell as f32;
    let before = b.species[other as usize].pop[r];
    b.smite(&w.grid, (rx as f32 + 0.5) * c, (ry as f32 + 0.5) * c, c * 2.0, 0.9, None);
    assert!(b.species[other as usize].pop[r] < before * 0.5);

    let bytes = save::to_bytes(&w, Some(&b)).unwrap();
    let p = save::from_bytes(&bytes).unwrap();
    let mut b2 = p.life.unwrap();
    assert_eq!(b2.species.len(), b.species.len());
    // After rebuilding the environment, the loaded copy continues exactly like the original.
    b2.refresh_env(&p.world);
    b.tick();
    b2.tick();
    for (x, y) in b.species.iter().zip(&b2.species) {
        assert_eq!(x.total.to_bits(), y.total.to_bits());
    }
}

#[test]
fn loads_milestone_1_saves() {
    let w = worldgen::generate(&WorldParams { seed: 2, size: WorldSize::Small, ..Default::default() });
    let v1 = worldgen::save::to_bytes(&w).unwrap();
    let p = save::from_bytes(&v1).unwrap();
    assert!(p.life.is_none());
    assert_eq!(p.world.content_hash(), w.content_hash());
}

// The most fertile region on each of the `n` biggest landmasses (by region count).
fn homelands(b: &Biosphere, n: usize) -> Vec<usize> {
    // Rust: a BTreeMap from landmass id to its regions, so the order is the same every run.
    let mut by_land: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for r in 0..env::COUNT {
        if b.env.capacity[r] > 0.0 && b.env.landmass[r] != worldgen::NO_FEATURE {
            by_land.entry(b.env.landmass[r]).or_default().push(r);
        }
    }
    let mut lands: Vec<Vec<usize>> = by_land.into_values().collect();
    lands.sort_by_key(|v| std::cmp::Reverse(v.len()));
    lands
        .iter()
        .take(n)
        // Rust: max_by on capacities; `copied()` turns the &usize into a usize.
        .filter_map(|v| v.iter().copied().max_by(|&x, &y| b.env.capacity[x].total_cmp(&b.env.capacity[y])))
        .collect()
}

#[test]
fn people_live_on_several_homelands_as_one_species() {
    let (_, mut b) = planet(7);
    let homes = homelands(&b, 2);
    assert_eq!(homes.len(), 2, "test world needs two landmasses");
    let traits = people::suggested_traits(&b.env, &homes);
    let record = People { description: "tall and furry".into(), portrait_png: vec![1, 2, 3], ..Default::default() };
    let id = b.bring_forth("Velari", traits, record, &homes).expect("placing should work");
    assert!(b.people().is_some_and(|p| p.id == id));
    // Both homelands are settled from the start.
    let s = &b.species[id as usize];
    assert!(homes.iter().all(|&r| s.pop[r] > b.env.present[r]));
    assert_eq!(s.people.as_ref().unwrap().homelands.len(), 2);
    // A second people isn't allowed while the first lives.
    assert!(matches!(b.bring_forth("Others", traits, People::default(), &homes), Err(PlaceError::AlreadyPresent(_))));
    for _ in 0..300 {
        b.tick();
    }
    let s = &b.species[id as usize];
    assert!(s.is_alive(), "the people died out within 300 years");
    // Cut off from each other, but still one species.
    assert!(s.children.is_empty(), "the people split into new species");
    // Each homeland's landmass still has some of them.
    for &h in &homes {
        let lm = b.env.landmass[h];
        let there: f32 = (0..env::COUNT).filter(|&r| b.env.landmass[r] == lm).map(|r| s.pop[r]).sum();
        assert!(there > 0.0, "the people vanished from landmass {lm}");
    }
}

#[test]
fn people_placement_errors() {
    let (_, mut b) = planet(3);
    let t = people::suggested_traits(&b.env, &[]);
    assert_eq!(b.bring_forth("X", t, People::default(), &[]), Err(PlaceError::NoHomeland));
    // Rust: `position` finds the first region with no plant capacity (sea or ice).
    let sea = (0..env::COUNT).position(|r| b.env.capacity[r] <= 0.0).unwrap();
    assert_eq!(b.bring_forth("X", t, People::default(), &[sea]), Err(PlaceError::Barren(sea)));
    assert!(b.people().is_none());
}

#[test]
fn people_survive_a_save() {
    let (w, mut b) = planet(11);
    let homes = homelands(&b, 1);
    let t = people::suggested_traits(&b.env, &homes);
    let png = vec![137u8, 80, 78, 71, 0, 255, 7];
    let record = People { sketch_png: png.clone(), icon_png: png.clone(), painted: true, ..Default::default() };
    let id = b.bring_forth("Kesh", t, record, &homes).unwrap();
    let bytes = save::to_bytes(&w, Some(&b)).unwrap();
    let back = save::from_bytes(&bytes).unwrap().life.unwrap();
    let p = back.species[id as usize].people.as_ref().expect("people record lost");
    assert_eq!(p.sketch_png, png);
    assert!(p.painted);
    assert!(matches!(back.events.last().map(|e| &e.kind), Some(EventKind::Arrival { .. })));
}

/// Tuning aid, not a check: how the people fare over 600 years and what they do
/// to the rest of life. Run with `cargo test --release people_impact -- --ignored --nocapture`.
#[test]
#[ignore]
fn people_impact() {
    for seed in [7u64, 21, 42] {
        let (_, base) = planet(seed);
        let mut a = base.clone();
        let mut b = base;
        let homes = homelands(&b, 2);
        let t = people::suggested_traits(&b.env, &homes);
        let id = b.bring_forth("V", t, People::default(), &homes).unwrap() as usize;
        for _ in 0..600 {
            a.tick();
            b.tick();
        }
        let s = &b.species[id];
        let land = (0..env::COUNT).filter(|&r| b.env.capacity[r] > 0.0).count();
        eprintln!(
            "seed {seed}: without {} living, with {} living; people alive {} range {}/{} regions, ~{:.0} head",
            a.living().count(), b.living().count(), s.is_alive(), s.range, land, b.head_count(s)
        );
    }
}

// The civilisation simulation sets the people's numbers itself: ecology must leave a managed
// population alone, and cleared land must hold fewer wild plants.
#[test]
fn managed_populations_and_cleared_land() {
    let (_, mut b) = planet(7);
    let id = b.living().max_by_key(|s| s.range).unwrap().id;
    b.species[id as usize].managed = true;
    let before = b.species[id as usize].pop.clone();
    b.tick();
    assert_eq!(b.species[id as usize].pop, before, "a managed population changed by itself");
    // Clear most of every region; plants fall well below what the climate allows.
    b.cleared = vec![0.8; env::COUNT];
    for _ in 0..20 {
        b.tick();
    }
    let (plants, cap): (f32, f32) = (b.plants.iter().sum(), b.env.capacity.iter().sum());
    assert!(plants < 0.35 * cap, "plants {plants} vs capacity {cap}");
    // The smite brush passes over managed populations.
    let r = b.species[id as usize].densest_region().unwrap();
    let (rx, ry) = env::rxy(r);
    let c = b.env.cell as f32;
    let before = b.species[id as usize].pop[r];
    let grid = worldgen::Grid::new(env::RW * b.env.cell, env::RH * b.env.cell);
    b.smite(&grid, rx as f32 * c + c / 2.0, ry as f32 * c + c / 2.0, c * 2.0, 1.0, None);
    assert_eq!(b.species[id as usize].pop[r], before);
}
