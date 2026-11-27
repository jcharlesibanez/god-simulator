use super::*;

// Small worlds keep the tests fast.
fn small(seed: u64) -> WorldParams {
    WorldParams { seed, size: WorldSize::Small, ..Default::default() }
}

#[test]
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
    for (seed, frac) in [(1, 0.66f32), (2, 0.4), (3, 0.85)] {
        let w = generate(&WorldParams { ocean_fraction: frac, ..small(seed) });
        let g = w.grid;
        // Measure the area-weighted share of the planet below sea level.
        let (mut sea, mut total) = (0.0, 0.0);
        for i in 0..g.len() {
            let wt = g.weight(g.xy(i).1);
            total += wt;
            if w.elevation[i] <= 0.0 {
                sea += wt;
            }
        }
        let got = sea / total;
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
        let f = w.feature_at(i).expect("cell without feature");
        assert_eq!(f.kind.is_water(), w.is_water(i));
    }
    // Feature cell counts must add up to the whole map, and names must be unique.
    let total: u32 = w.features.iter().map(|f| f.cells).sum();
    assert_eq!(total as usize, w.grid.len());
    assert!(w.features.iter().any(|f| f.kind == FeatureKind::Ocean));
    assert!(w.features.iter().any(|f| f.kind == FeatureKind::Continent));
    let names: std::collections::HashSet<_> = w.features.iter().map(|f| &f.name).collect();
    assert_eq!(names.len(), w.features.len(), "duplicate names");
}

#[test]
fn names_survive_recompute_and_edits() {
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
    assert!(matches!(save::from_bytes(b"nope"), Err(save::SaveError::NotASave)));
}

#[test]
fn biomes_are_varied() {
    let w = generate(&WorldParams { size: WorldSize::Medium, ..small(1) });
    let kinds: std::collections::HashSet<_> = w.biome.iter().copied().collect();
    // A Medium Earth-like world should show most biomes.
    assert!(kinds.len() >= 11, "only {} biomes: {kinds:?}", kinds.len());
}
