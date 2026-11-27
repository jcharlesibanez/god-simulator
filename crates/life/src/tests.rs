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
