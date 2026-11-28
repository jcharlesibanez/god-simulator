//! Nameable geographic features: oceans, seas, lakes, continents, islands.

use crate::grid::Grid;
use crate::names;
use crate::rng::Rng;
use serde::{Deserialize, Serialize};
// Rust: braces import several names from one path at once.
use std::collections::{HashMap, HashSet, VecDeque};

// Sentinel for "cell belongs to no feature".
pub const NO_FEATURE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeatureKind {
    Ocean,
    Sea,
    Lake,
    Continent,
    Island,
}

impl FeatureKind {
    pub fn is_water(self) -> bool {
        matches!(self, FeatureKind::Ocean | FeatureKind::Sea | FeatureKind::Lake)
    }

    // Rust: `self` by value is fine here because FeatureKind is Copy.
    pub fn label(self) -> &'static str {
        match self {
            FeatureKind::Ocean => "Ocean",
            FeatureKind::Sea => "Sea",
            FeatureKind::Lake => "Lake",
            FeatureKind::Continent => "Continent",
            FeatureKind::Island => "Island",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
// Rust: Feature holds a String, so it can't be Copy; copying it takes an explicit .clone().
pub struct Feature {
    pub id: u32,
    pub kind: FeatureKind,
    pub name: String,
    /// True once the player has renamed it.
    pub custom_name: bool,
    pub cells: u32,
    pub area_km2: f64,
    /// Best label position: the cell farthest from the feature's edge.
    pub anchor: (u32, u32),
    /// How far (in cells) the anchor is from the edge; a measure of how much
    /// room the label has.
    pub anchor_room: u32,
}

// Output of detection: which feature each cell is in, plus the features themselves.
pub struct FeatureMap {
    pub feature_of: Vec<u32>,
    pub features: Vec<Feature>,
}

/// Partitions the map into features. `is_water` is the final water mask
/// (sea + lakes).
pub fn detect(grid: &Grid, seed: u64, is_water: &[bool]) -> FeatureMap {
    let n = grid.len();
    // Total planet area in cell-weight units.
    let total_w: f64 = (0..grid.height).map(|y| grid.weight(y)).sum::<f64>() * grid.width as f64;
    let mut feature_of = vec![NO_FEATURE; n];
    // Kind of each feature, indexed by feature id.
    let mut kinds: Vec<FeatureKind> = Vec::new();

    // --- Water ---
    // Find connected bodies of water.
    // Rust: destructure the returned tuple straight into two variables.
    let (wlabels, wsizes) = grid.label_components(is_water);
    // True (area-weighted) size of each water body.
    let mut warea = vec![0f64; wsizes.len()];
    for i in 0..n {
        if wlabels[i] != u32::MAX {
            warea[wlabels[i] as usize] += grid.weight(grid.xy(i).1);
        }
    }
    // Distance from land through water, used to find open-ocean points.
    // Rust: `!w` on a &bool works because operators auto-dereference references to Copy types.
    let land: Vec<bool> = is_water.iter().map(|w| !w).collect();
    let dist_to_land = grid.distance_from(&land, is_water);

    // Rust: `&area` copies the f64 out of the reference the iterator yields.
    for (comp, &area) in warea.iter().enumerate() {
        let frac = area / total_w;
        // Bodies over 2% of the planet are oceans; smaller ones are seas or lakes.
        if frac >= 0.02 {
            // A world ocean: split into basins grown from the points farthest from land.
            // All cells in this water body.
            let cells: Vec<usize> = (0..n).filter(|&i| wlabels[i] == comp as u32).collect();
            // About one ocean per 13% of the planet, between 1 and 8.
            let k = ((frac / 0.13).round() as usize).clamp(1, 8);
            let seeds = pick_basin_seeds(grid, &cells, &dist_to_land, k);
            // Reserve one feature id per basin.
            let first = kinds.len() as u32;
            // Rust: iterate by reference just to count; `_` discards each item.
            for _ in &seeds {
                kinds.push(FeatureKind::Ocean);
            }
            let mut q = VecDeque::new();
            // Grow all basins at once from their seeds (multi-source BFS) so each cell joins the nearest.
            for (s, &c) in seeds.iter().enumerate() {
                feature_of[c] = first + s as u32;
                q.push_back(c);
            }
            while let Some(c) = q.pop_front() {
                let f = feature_of[c];
                grid.for_n4(c, |m| {
                    // Stay inside this water body and claim unclaimed cells.
                    // Rust: this closure both reads `wlabels` and writes `feature_of` and `q`. The borrow checker allows it because nothing else touches them while it runs.
                    if wlabels[m] == comp as u32 && feature_of[m] == NO_FEATURE {
                        feature_of[m] = f;
                        q.push_back(m);
                    }
                });
            }
        } else {
            let id = kinds.len() as u32;
            // Over 0.15% of the planet is a sea, smaller is a lake.
            kinds.push(if frac >= 0.0015 { FeatureKind::Sea } else { FeatureKind::Lake });
            for i in 0..n {
                if wlabels[i] == comp as u32 {
                    feature_of[i] = id;
                }
            }
        }
    }

    // --- Land ---
    // Find connected landmasses and their areas.
    let (llabels, lsizes) = grid.label_components(&land);
    let mut larea = vec![0f64; lsizes.len()];
    for i in 0..n {
        if llabels[i] != u32::MAX {
            larea[llabels[i] as usize] += grid.weight(grid.xy(i).1);
        }
    }
    // Land feature ids come after all the water ones.
    let land_base = kinds.len() as u32;
    // Rust: `for &a in &vec` borrows the Vec and copies out each f64.
    for &a in &larea {
        // Over 1.2% of the planet is a continent, smaller is an island.
        kinds.push(if a / total_w >= 0.012 { FeatureKind::Continent } else { FeatureKind::Island });
    }
    for i in 0..n {
        if llabels[i] != u32::MAX {
            // Land labels map directly onto feature ids.
            feature_of[i] = land_base + llabels[i];
        }
    }

    // Compute sizes and label positions, then give everything a unique random name.
    let mut features = build_features(grid, &feature_of, &kinds);
    let mut rng = Rng::derive(seed, 0xFEA7);
    let mut used = HashSet::new();
    // Rust: `&mut features` iterates with mutable references, so each feature can be changed in place.
    for f in &mut features {
        f.name = fresh_name(&mut rng, f.kind, &mut used);
    }
    FeatureMap { feature_of, features }
}

// Choose up to k well-separated open-ocean points to grow ocean basins from.
fn pick_basin_seeds(grid: &Grid, cells: &[usize], dist: &[u32], k: usize) -> Vec<usize> {
    // Rust: to_vec() copies a borrowed slice into a new owned Vec we're allowed to sort.
    let mut sorted: Vec<usize> = cells.to_vec();
    // Farthest-from-land first (ties by index for determinism).
    sorted.sort_by(|&a, &b| dist[b].cmp(&dist[a]).then(a.cmp(&b)));
    let mut seeds: Vec<usize> = Vec::new();
    // Start demanding 70° of separation; relax it if we can't fit k seeds.
    let mut min_sep = 70f64.to_radians();
    while seeds.len() < k && min_sep > 10f64.to_radians() {
        for &c in &sorted {
            if seeds.len() >= k {
                break;
            }
            let p = grid.unit(c);
            // Accept the cell only if it's far enough (great-circle angle) from every seed so far.
            // Rust: all() returns true if the closure is true for every item (and stops at the first false).
            let far = seeds.iter().all(|&s| {
                let q = grid.unit(s);
                let d = (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]).clamp(-1.0, 1.0).acos();
                d >= min_sep
            });
            if far {
                seeds.push(c);
            }
        }
        // Couldn't place them all: loosen the spacing and try again.
        min_sep *= 0.7;
    }
    // Always return at least one seed.
    if seeds.is_empty() {
        seeds.push(sorted[0]);
    }
    seeds
}

fn build_features(grid: &Grid, feature_of: &[u32], kinds: &[FeatureKind]) -> Vec<Feature> {
    let n = grid.len();
    // Tally cell count and real area per feature.
    let mut cells = vec![0u32; kinds.len()];
    let mut area = vec![0f64; kinds.len()];
    // Rust: iter().enumerate() yields (index, &value) pairs, so we get the cell index and its feature without indexing by hand.
    for (i, &f) in feature_of.iter().enumerate().take(n) {
        let f = f as usize;
        cells[f] += 1;
        area[f] += grid.cell_area_km2(grid.xy(i).1);
    }
    // Distance from each feature's edge, for label placement.
    // Rust: a closure can contain several statements and end with an expression (`e`), which is its result.
    let edge: Vec<bool> = (0..n)
        .map(|i| {
            let mut e = false;
            grid.for_n4(i, |j| e |= feature_of[j] != feature_of[i]);
            e
        })
        .collect();
    // Every cell is passable when measuring distance from edges.
    let all = vec![true; n];
    let dist = grid.distance_from(&edge, &all);
    // Best (cell, score) per feature; usize::MAX = none yet.
    let mut anchor = vec![(usize::MAX, 0u32); kinds.len()];
    for i in 0..n {
        let f = feature_of[i] as usize;
        // Prefer cells away from the poles where labels get distorted.
        let (_, y) = grid.xy(i);
        let score = (dist[i] as f64 * grid.weight(y).sqrt() * 1000.0) as u32;
        // Keep the highest-scoring cell.
        if anchor[f].0 == usize::MAX || score > anchor[f].1 {
            anchor[f] = (i, score);
        }
    }
    (0..kinds.len())
        // Rust: the closure builds one Feature per id; String::new() is an empty owned string, filled in later.
        .map(|f| {
            let (x, y) = grid.xy(anchor[f].0);
            Feature {
                id: f as u32,
                kind: kinds[f],
                name: String::new(),
                custom_name: false,
                cells: cells[f],
                area_km2: area[f],
                anchor: (x as u32, y as u32),
                anchor_room: dist[anchor[f].0],
            }
        })
        .collect()
}

// Generate a name not already in `used` (and record it).
pub fn fresh_name(rng: &mut Rng, kind: FeatureKind, used: &mut HashSet<String>) -> String {
    for _ in 0..1000 {
        let b = names::base_name(rng);
        // Rust: format! builds a new String; `{b}` inserts the variable b.
        let full = match kind {
            FeatureKind::Ocean => format!("{b} Ocean"),
            FeatureKind::Sea => format!("{b} Sea"),
            FeatureKind::Lake => format!("Lake {b}"),
            // Land gets the bare name; water gets a suffix or prefix.
            FeatureKind::Continent | FeatureKind::Island => b,
        };
        // insert() returns false if the name was taken, so we retry.
        // Rust: the set takes ownership of what we insert, so we insert a clone and keep the original to return.
        if used.insert(full.clone()) {
            return full;
        }
    }
    // Rust: .into() converts the &str literal into the String return type (via the Into trait).
    "Nameless".into()
}

/// After a recompute, carry names over from the previous feature map: each new
/// feature inherits the name of the old feature it overlaps most (water to
/// water, land to land), each old name used at most once.
// Rust: `new` is just a parameter name here — Rust has no `new` keyword.
pub fn inherit_names(new: &mut FeatureMap, old_of: &[u32], old: &[Feature], seed: u64, salt: u64) {
    // Count shared cells for every (new feature, old feature) pair.
    let mut overlap: HashMap<(u32, u32), u32> = HashMap::new();
    for (i, &nf) in new.feature_of.iter().enumerate() {
        let of = old_of[i];
        // Skip cells with no valid old feature.
        if of == NO_FEATURE || (of as usize) >= old.len() {
            continue;
        }
        // Only match water with water and land with land.
        if new.features[nf as usize].kind.is_water() == old[of as usize].kind.is_water() {
            // Rust: the entry API looks a key up once: or_default() inserts 0 if it's missing, and returns a &mut to the count, which `*` dereferences to increment.
            *overlap.entry((nf, of)).or_default() += 1;
        }
    }
    // Rust: into_iter() consumes the HashMap (it can't be used afterwards), yielding owned (key, value) pairs.
    let mut pairs: Vec<((u32, u32), u32)> = overlap.into_iter().collect();
    // Greedy matching: biggest overlaps first.
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut new_done = vec![false; new.features.len()];
    let mut old_done = vec![false; old.len()];
    let mut used: HashSet<String> = HashSet::new();
    for ((nf, of), _) in pairs {
        // Each new and old feature can be matched once.
        if new_done[nf as usize] || old_done[of as usize] {
            continue;
        }
        new_done[nf as usize] = true;
        old_done[of as usize] = true;
        // Rust: two borrows at once is fine here: `o` reads from `old`, and `f` mutably borrows a different collection, `new`.
        let o = &old[of as usize];
        let f = &mut new.features[nf as usize];
        f.name = o.name.clone();
        // Keep whether the player chose this name.
        f.custom_name = o.custom_name;
        used.insert(f.name.clone());
    }
    // Unmatched new features get fresh names; the salt avoids repeating earlier rolls.
    let mut rng = Rng::derive(seed, 0xFEA7 ^ salt);
    for (k, f) in new.features.iter_mut().enumerate() {
        if !new_done[k] {
            f.name = fresh_name(&mut rng, f.kind, &mut used);
        }
    }
}
