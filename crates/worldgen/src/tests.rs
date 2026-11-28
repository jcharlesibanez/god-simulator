// Rust: tests.rs is a child module of lib.rs, so `super::*` brings in everything from the library.
use super::*;

// Small worlds keep the tests fast.
fn small(seed: u64) -> WorldParams {
    // Rust: `..Default::default()` is struct update syntax: fill every field not listed from the defaults.
    WorldParams { seed, size: WorldSize::Small, ..Default::default() }
}

#[test]
// Rust: #[test] functions run with `cargo test`; any panic, including a failed assert, fails that test.
fn deterministic() {
    // Same seed twice must match exactly; a different seed must differ.
    let a = generate(&small(42));
    let b = generate(&small(42));
    assert_eq!(a.content_hash(), b.content_hash());
    let c = generate(&small(43));
    assert_ne!(a.content_hash(), c.content_hash());
}

#[test]
fn sea_fraction_matches_target() {
    // Rust: arrays can be iterated directly by value. The f32 suffix on the first literal sets the type for the rest.
    for (seed, frac) in [(1, 0.66f32), (2, 0.4), (3, 0.85)] {
        let w = generate(&WorldParams { ocean_fraction: frac, ..small(seed) });
        let g = w.grid;
        // Measure the area-weighted share of the planet below sea level.
        let (mut sea, mut total) = (0.0, 0.0);
        // Rust: enumerate() pairs each elevation with its cell index.
        for (i, &e) in w.elevation.iter().enumerate() {
            let wt = g.weight(g.xy(i).1);
            total += wt;
            if e <= 0.0 {
                sea += wt;
            }
        }
        let got = sea / total;
        // Rust: assert! takes an optional format string, printed on failure.
        assert!((got - frac as f64).abs() < 0.02, "seed {seed}: wanted {frac}, got {got}");
    }
}

#[test]
fn rivers_flow_downhill_to_water() {
    let w = generate(&small(7));
    let mut rivers = 0;
    for i in 0..w.grid.len() {
        if w.elevation[i] <= 0.0 {
            continue;
        }
        let d = w.downstream[i];
        // Every land cell must drain somewhere, and never uphill.
        assert_ne!(d, hydrology::NO_CELL, "land cell {i} has no outlet");
        let d = d as usize;
        assert!(
            w.elevation[d] <= 0.0 || w.surface[d] < w.surface[i],
            "cell {i} drains uphill"
        );
        if w.is_river(i) {
            rivers += 1;
        }
        // Following downstream always reaches the sea.
    }
    assert!(rivers > 50, "expected some rivers, got {rivers}");
    // Spot-check full paths.
    // Follow the downstream chain from every 997th cell; it must hit the sea without looping.
    for start in (0..w.grid.len()).step_by(997) {
        let mut c = start;
        let mut steps = 0;
        while w.elevation[c] > 0.0 {
            c = w.downstream[c] as usize;
            steps += 1;
            assert!(steps < w.grid.len(), "drainage loop from {start}");
        }
    }
}

#[test]
fn seam_is_continuous() {
    let w = generate(&small(11));
    let g = w.grid;
    let (mut seam, mut interior) = (0.0f64, 0.0f64);
    for y in 0..g.height {
        // Rust: closure parameter types can be inferred from use (x: usize here).
        let e = |x| w.elevation[g.idx(x, y)] as f64;
        // Compare the jump across the wrap seam with a jump in the middle of the map.
        seam += (e(0) - e(g.width - 1)).abs();
        interior += (e(g.width / 2) - e(g.width / 2 - 1)).abs();
    }
    assert!(seam < interior * 2.0 + 1.0, "seam {seam} vs interior {interior}");
}

#[test]
fn every_cell_has_one_feature_of_matching_type() {
    let w = generate(&small(5));
    for i in 0..w.grid.len() {
        // Rust: expect() is unwrap() with a custom panic message.
        let f = w.feature_at(i).expect("cell without feature");
        assert_eq!(f.kind.is_water(), w.is_water(i));
    }
    // Feature cell counts must add up to the whole map, and names must be unique.
    let total: u32 = w.features.iter().map(|f| f.cells).sum();
    assert_eq!(total as usize, w.grid.len());
    assert!(w.features.iter().any(|f| f.kind == FeatureKind::Ocean));
    assert!(w.features.iter().any(|f| f.kind == FeatureKind::Continent));
    // Rust: HashSet<_> lets the compiler infer the element type (&String). Collecting into a set drops duplicates.
    let names: std::collections::HashSet<_> = w.features.iter().map(|f| &f.name).collect();
    assert_eq!(names.len(), w.features.len(), "duplicate names");
}

#[test]
fn names_survive_recompute_and_edits() {
    // Rust: max_by_key and find (below) return Options; unwrap() asserts they found something.
    let mut w = generate(&small(9));
    let ocean = w.features.iter().find(|f| f.kind == FeatureKind::Ocean).unwrap().id;
    let cont = w.features.iter().filter(|f| f.kind == FeatureKind::Continent).max_by_key(|f| f.cells).unwrap();
    let (cont_id, cont_anchor) = (cont.id, cont.anchor);
    w.rename(ocean, "Sea of Tranquility");
    w.rename(cont_id, "Pangaea");
    let ocean_anchor = w.features[ocean as usize].anchor;

    // Raise a new island somewhere in the ocean, away from the anchors.
    let g = w.grid;
    // Find a deep-ocean cell at least 30 cells from both named features' anchors.
    let deep = (0..g.len())
        .filter(|&i| w.elevation[i] < -2000.0)
        .find(|&i| {
            let (x, y) = g.xy(i);
            // Rust: a closure defined inside another closure, capturing x and y from it.
            let far = |a: (u32, u32)| {
                g.dx(x as f32, a.0 as f32).abs() > 30.0 || (y as i64 - a.1 as i64).abs() > 30
            };
            far(ocean_anchor) && far(cont_anchor)
        })
        .unwrap();
    let (x, y) = g.xy(deep);
    // Brush it up 10 times to make an island, then recompute.
    for _ in 0..10 {
        w.apply_brush(x as f32, y as f32, 5.0, 1500.0);
    }
    w.recompute_derived();

    // Name of the feature now at a given anchor cell.
    // Rust: taking `w` as a parameter, rather than capturing it, lets us call this after `w` has been modified.
    let at = |w: &World, a: (u32, u32)| w.feature_at(g.idx(a.0 as usize, a.1 as usize)).unwrap().name.clone();
    assert_eq!(at(&w, ocean_anchor), "Sea of Tranquility");
    assert_eq!(at(&w, cont_anchor), "Pangaea");
    assert!(!w.is_water(deep), "brushed cell should be land now");
}

#[test]
fn save_roundtrip() {
    let mut w = generate(&small(3));
    w.rename(0, "Testing Ocean");
    let bytes = save::to_bytes(&w).unwrap();
    let back = save::from_bytes(&bytes).unwrap();
    assert_eq!(back.content_hash(), w.content_hash());
    assert_eq!(back.features[0].name, "Testing Ocean");
    assert!(back.features[0].custom_name);
    // Garbage input must be rejected, not crash.
    // Rust: matches! with Err(...) checks we got that specific error variant.
    assert!(matches!(save::from_bytes(b"nope"), Err(save::SaveError::NotASave)));
}

#[test]
fn biomes_are_varied() {
    let w = generate(&WorldParams { size: WorldSize::Medium, ..small(1) });
    let kinds: std::collections::HashSet<_> = w.biome.iter().copied().collect();
    // A Medium Earth-like world should show most biomes.
    assert!(kinds.len() >= 11, "only {} biomes: {kinds:?}", kinds.len());
}

#[test]
fn geology_covers_the_land_and_varies() {
    let w = generate(&small(9));
    let geo = &w.geology;
    assert!(geo.is_ready(w.grid.len()));
    let land: Vec<usize> = (0..w.grid.len()).filter(|&i| !w.is_water(i)).collect();
    // Every land cell has bedrock, and no water cell does.
    // Rust: `iter().all(..)` is true only if the closure holds for every element.
    assert!(land.iter().all(|&i| geo.bedrock[i] != geology::NO_MINERAL));
    assert!((0..w.grid.len()).filter(|&i| w.is_water(i)).all(|i| geo.bedrock[i] == geology::NO_MINERAL));
    // Deposits are scattered: present, but on a minority of the land.
    let with_deposit = land.iter().filter(|&&i| geo.deposit[i] != geology::NO_MINERAL).count();
    let share = with_deposit as f32 / land.len() as f32;
    assert!(share > 0.03 && share < 0.6, "deposits on {share:.2} of the land");
    // At least one ore and one clay actually occur somewhere.
    let occurs = |test: &dyn Fn(&geology::Props) -> bool| {
        land.iter().any(|&i| geo.deposit[i] != geology::NO_MINERAL && test(&geo.minerals[geo.deposit[i] as usize].props))
    };
    assert!(occurs(&|p| p.reducible > 0.0), "no ore anywhere");
    assert!(occurs(&|p| p.plasticity > 0.5), "no clay anywhere");
    // Same seed, same geology; another seed, another catalogue.
    let again = generate(&small(9));
    assert_eq!(geo.deposit, again.geology.deposit);
    let other = generate(&small(10));
    assert_ne!(geo.minerals[0].props, other.geology.minerals[0].props);
}
