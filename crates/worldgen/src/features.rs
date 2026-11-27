//! Nameable geographic features: oceans, seas, lakes, continents, islands.

use crate::grid::Grid;
use crate::names;
use crate::rng::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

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

pub struct FeatureMap {
    pub feature_of: Vec<u32>,
    pub features: Vec<Feature>,
}

/// Partitions the map into features. `is_water` is the final water mask
/// (sea + lakes).
pub fn detect(grid: &Grid, seed: u64, is_water: &[bool]) -> FeatureMap {
    let n = grid.len();
    let total_w: f64 = (0..grid.height).map(|y| grid.weight(y)).sum::<f64>() * grid.width as f64;
    let mut feature_of = vec![NO_FEATURE; n];
    let mut kinds: Vec<FeatureKind> = Vec::new();

    // --- Water ---
    let (wlabels, wsizes) = grid.label_components(is_water);
    let mut warea = vec![0f64; wsizes.len()];
    for i in 0..n {
        if wlabels[i] != u32::MAX {
            warea[wlabels[i] as usize] += grid.weight(grid.xy(i).1);
        }
    }
    let land: Vec<bool> = is_water.iter().map(|w| !w).collect();
    let dist_to_land = grid.distance_from(&land, is_water);

    for (comp, &area) in warea.iter().enumerate() {
        let frac = area / total_w;
        if frac >= 0.02 {
            // A world ocean: split into basins grown from the points farthest from land.
            let cells: Vec<usize> = (0..n).filter(|&i| wlabels[i] == comp as u32).collect();
            let k = ((frac / 0.13).round() as usize).clamp(1, 8);
            let seeds = pick_basin_seeds(grid, &cells, &dist_to_land, k);
            let first = kinds.len() as u32;
            for _ in &seeds {
                kinds.push(FeatureKind::Ocean);
            }
            let mut q = VecDeque::new();
            for (s, &c) in seeds.iter().enumerate() {
                feature_of[c] = first + s as u32;
                q.push_back(c);
            }
            while let Some(c) = q.pop_front() {
                let f = feature_of[c];
                grid.for_n4(c, |m| {
                    if wlabels[m] == comp as u32 && feature_of[m] == NO_FEATURE {
                        feature_of[m] = f;
                        q.push_back(m);
                    }
                });
            }
        } else {
            let id = kinds.len() as u32;
            kinds.push(if frac >= 0.0015 { FeatureKind::Sea } else { FeatureKind::Lake });
            for i in 0..n {
                if wlabels[i] == comp as u32 {
                    feature_of[i] = id;
                }
            }
        }
    }

    // --- Land ---
    let (llabels, lsizes) = grid.label_components(&land);
    let mut larea = vec![0f64; lsizes.len()];
    for i in 0..n {
        if llabels[i] != u32::MAX {
            larea[llabels[i] as usize] += grid.weight(grid.xy(i).1);
        }
    }
    let land_base = kinds.len() as u32;
    for &a in &larea {
        kinds.push(if a / total_w >= 0.012 { FeatureKind::Continent } else { FeatureKind::Island });
    }
    for i in 0..n {
        if llabels[i] != u32::MAX {
            feature_of[i] = land_base + llabels[i];
        }
    }

    let mut features = build_features(grid, &feature_of, &kinds);
    let mut rng = Rng::derive(seed, 0xFEA7);
    let mut used = HashSet::new();
    for f in &mut features {
        f.name = fresh_name(&mut rng, f.kind, &mut used);
    }
    FeatureMap { feature_of, features }
}

fn pick_basin_seeds(grid: &Grid, cells: &[usize], dist: &[u32], k: usize) -> Vec<usize> {
    let mut sorted: Vec<usize> = cells.to_vec();
    sorted.sort_by(|&a, &b| dist[b].cmp(&dist[a]).then(a.cmp(&b)));
    let mut seeds: Vec<usize> = Vec::new();
    let mut min_sep = 70f64.to_radians();
    while seeds.len() < k && min_sep > 10f64.to_radians() {
        for &c in &sorted {
            if seeds.len() >= k {
                break;
            }
            let p = grid.unit(c);
            let far = seeds.iter().all(|&s| {
                let q = grid.unit(s);
                let d = (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]).clamp(-1.0, 1.0).acos();
                d >= min_sep
            });
            if far {
                seeds.push(c);
            }
        }
        min_sep *= 0.7;
    }
    if seeds.is_empty() {
        seeds.push(sorted[0]);
    }
    seeds
}

fn build_features(grid: &Grid, feature_of: &[u32], kinds: &[FeatureKind]) -> Vec<Feature> {
    let n = grid.len();
    let mut cells = vec![0u32; kinds.len()];
    let mut area = vec![0f64; kinds.len()];
    for i in 0..n {
        let f = feature_of[i] as usize;
        cells[f] += 1;
        area[f] += grid.cell_area_km2(grid.xy(i).1);
    }
    // Distance from each feature's edge, for label placement.
    let edge: Vec<bool> = (0..n)
        .map(|i| {
            let mut e = false;
            grid.for_n4(i, |j| e |= feature_of[j] != feature_of[i]);
            e
        })
        .collect();
    let all = vec![true; n];
    let dist = grid.distance_from(&edge, &all);
    let mut anchor = vec![(usize::MAX, 0u32); kinds.len()];
    for i in 0..n {
        let f = feature_of[i] as usize;
        // Prefer cells away from the poles where labels get distorted.
        let (_, y) = grid.xy(i);
        let score = (dist[i] as f64 * grid.weight(y).sqrt() * 1000.0) as u32;
        if anchor[f].0 == usize::MAX || score > anchor[f].1 {
            anchor[f] = (i, score);
        }
    }
    (0..kinds.len())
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

pub fn fresh_name(rng: &mut Rng, kind: FeatureKind, used: &mut HashSet<String>) -> String {
    for _ in 0..1000 {
        let b = names::base_name(rng);
        let full = match kind {
            FeatureKind::Ocean => format!("{b} Ocean"),
            FeatureKind::Sea => format!("{b} Sea"),
            FeatureKind::Lake => format!("Lake {b}"),
            FeatureKind::Continent | FeatureKind::Island => b,
        };
        if used.insert(full.clone()) {
            return full;
        }
    }
    "Nameless".into()
}

/// After a recompute, carry names over from the previous feature map: each new
/// feature inherits the name of the old feature it overlaps most (water to
/// water, land to land), each old name used at most once.
pub fn inherit_names(new: &mut FeatureMap, old_of: &[u32], old: &[Feature], seed: u64, salt: u64) {
    let mut overlap: HashMap<(u32, u32), u32> = HashMap::new();
    for (i, &nf) in new.feature_of.iter().enumerate() {
        let of = old_of[i];
        if of == NO_FEATURE || (of as usize) >= old.len() {
            continue;
        }
        if new.features[nf as usize].kind.is_water() == old[of as usize].kind.is_water() {
            *overlap.entry((nf, of)).or_default() += 1;
        }
    }
    let mut pairs: Vec<((u32, u32), u32)> = overlap.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut new_done = vec![false; new.features.len()];
    let mut old_done = vec![false; old.len()];
    let mut used: HashSet<String> = HashSet::new();
    for ((nf, of), _) in pairs {
        if new_done[nf as usize] || old_done[of as usize] {
            continue;
        }
        new_done[nf as usize] = true;
        old_done[of as usize] = true;
        let o = &old[of as usize];
        let f = &mut new.features[nf as usize];
        f.name = o.name.clone();
        f.custom_name = o.custom_name;
        used.insert(f.name.clone());
    }
    let mut rng = Rng::derive(seed, 0xFEA7 ^ salt);
    for (k, f) in new.features.iter_mut().enumerate() {
        if !new_done[k] {
            f.name = fresh_name(&mut rng, f.kind, &mut used);
        }
    }
}
