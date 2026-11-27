//! Tectonic plates and elevation.

use crate::grid::Grid;
use crate::noise::Fbm;
use crate::rng::Rng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plate {
    pub center: [f64; 3],
    /// Tangent velocity at the plate centre.
    pub velocity: [f64; 3],
    pub continental: bool,
    /// Size bias for the power-diagram assignment (bigger = larger plate).
    pub weight: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn make_plates(seed: u64, n_plates: usize, n_continents: usize) -> Vec<Plate> {
    let mut rng = Rng::derive(seed, 1);
    let n_plates = n_plates.max(2);
    let n_cont = n_continents.clamp(1, n_plates);
    let mut plates: Vec<Plate> = (0..n_plates)
        .map(|_| {
            let center = rng.unit_vec3();
            // Random tangent direction: project a random vector onto the tangent plane.
            let r = rng.unit_vec3();
            let t = normalize(sub(r, {
                let d = dot(r, center);
                [center[0] * d, center[1] * d, center[2] * d]
            }));
            let speed = rng.range(0.3, 1.0);
            Plate {
                center,
                velocity: [t[0] * speed, t[1] * speed, t[2] * speed],
                continental: false,
                weight: rng.range(0.0, 0.35),
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..n_plates).collect();
    rng.shuffle(&mut order);
    for &i in order.iter().take(n_cont) {
        plates[i].continental = true;
    }
    plates
}

/// Assigns each cell to a plate. Positions are domain-warped by noise so plate
/// boundaries are irregular rather than straight Voronoi edges.
pub fn assign_plates(grid: &Grid, seed: u64, plates: &[Plate]) -> Vec<u16> {
    let warp = [
        Fbm::new(seed ^ 0xA1, 4, 1.6),
        Fbm::new(seed ^ 0xB2, 4, 1.6),
        Fbm::new(seed ^ 0xC3, 4, 1.6),
    ];
    (0..grid.len())
        .into_par_iter()
        .map(|i| {
            let p = grid.unit(i);
            let q = normalize([
                p[0] + 0.35 * warp[0].get(p),
                p[1] + 0.35 * warp[1].get(p),
                p[2] + 0.35 * warp[2].get(p),
            ]);
            let mut best = 0;
            let mut best_score = f64::MIN;
            for (k, pl) in plates.iter().enumerate() {
                let s = dot(q, pl.center) + pl.weight;
                if s > best_score {
                    best_score = s;
                    best = k;
                }
            }
            best as u16
        })
        .collect()
}

/// Uplift (+) or subsidence (−) caused by plate interactions, in abstract
/// units roughly in [-1, 1].
fn boundary_uplift(grid: &Grid, plate_of: &[u16], plates: &[Plate]) -> Vec<f32> {
    let n = grid.len();
    // Stress at boundary cells.
    let mut stress = vec![0f32; n];
    let mut is_boundary = vec![false; n];
    for i in 0..n {
        let pi = plate_of[i] as usize;
        let mut acc = 0.0;
        let mut cnt = 0;
        grid.for_n4(i, |j| {
            let pj = plate_of[j] as usize;
            if pj != pi {
                // Direction between plate centres: consistent along the whole
                // boundary (local cell directions are jittery and cause streaks).
                let dir = normalize(sub(plates[pj].center, plates[pi].center));
                let rel = sub(plates[pi].velocity, plates[pj].velocity);
                let conv = dot(rel, dir); // > 0: plates collide
                let ci = plates[pi].continental;
                let cj = plates[pj].continental;
                let u = if conv > 0.0 {
                    match (ci, cj) {
                        (true, true) => conv * 1.0,   // continental collision: high ranges
                        (true, false) => conv * 0.75, // subduction under us: coastal ranges
                        (false, true) => -conv * 0.4, // we subduct: trench
                        (false, false) => conv * 0.45, // island arcs
                    }
                } else {
                    let d = -conv;
                    if ci { -d * 0.25 } else { d * 0.15 } // rift valley / mid-ocean ridge
                };
                acc += u;
                cnt += 1;
            }
        });
        if cnt > 0 {
            stress[i] = (acc / cnt as f64) as f32;
            is_boundary[i] = true;
        }
    }

    // Spread stress inland with a smooth falloff, carrying the nearest
    // boundary's value along with the BFS.
    let radius = (grid.width as f32 / 45.0).max(3.0);
    let max_d = radius.ceil() as u32;
    let mut dist = vec![u32::MAX; n];
    let mut src = vec![0f32; n];
    let mut q = VecDeque::new();
    for i in 0..n {
        if is_boundary[i] {
            dist[i] = 0;
            src[i] = stress[i];
            q.push_back(i);
        }
    }
    while let Some(c) = q.pop_front() {
        let d = dist[c] + 1;
        if d > max_d {
            continue;
        }
        let s = src[c];
        let pc = plate_of[c];
        grid.for_n4(c, |m| {
            if dist[m] == u32::MAX && plate_of[m] == pc {
                dist[m] = d;
                src[m] = s;
                q.push_back(m);
            }
        });
    }
    let mut uplift: Vec<f32> = (0..n)
        .map(|i| {
            if dist[i] == u32::MAX {
                0.0
            } else {
                let t = (1.0 - dist[i] as f32 / radius).max(0.0);
                src[i] * t * t
            }
        })
        .collect();
    grid.blur(&mut uplift, (radius / 6.0).max(1.0) as usize, 2);
    uplift
}

/// Elevation in metres relative to sea level, chosen so that `ocean_fraction`
/// of the planet's surface area is below sea level.
pub fn elevation(
    grid: &Grid,
    seed: u64,
    plate_of: &[u16],
    plates: &[Plate],
    ocean_fraction: f32,
) -> Vec<f32> {
    let n = grid.len();
    let mut base: Vec<f32> = (0..n)
        .map(|i| if plates[plate_of[i] as usize].continental { 0.45 } else { -0.45 })
        .collect();
    // Soften plate edges into continental shelves.
    let blur_r = (grid.width / 200).max(1);
    grid.blur(&mut base, blur_r, 3);

    let uplift = boundary_uplift(grid, plate_of, plates);

    let shape = Fbm::new(seed ^ 0x51, 7, 1.7);
    let ridges = Fbm::new(seed ^ 0x52, 5, 3.0);
    let raw: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|i| {
            let p = grid.unit(i);
            let u = uplift[i] as f64;
            let mountains = if u > 0.0 { u * (0.55 + 0.6 * ridges.ridged(p)) } else { u };
            (base[i] as f64 + 0.5 * mountains + 0.38 * shape.get(p)) as f32
        })
        .collect();

    // Area-weighted percentile for sea level.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| raw[a].total_cmp(&raw[b]).then(a.cmp(&b)));
    let total: f64 = (0..grid.height).map(|y| grid.weight(y)).sum::<f64>() * grid.width as f64;
    let target = total * ocean_fraction.clamp(0.02, 0.98) as f64;
    let mut acc = 0.0;
    let mut sea = raw[order[0]];
    for &i in &order {
        acc += grid.weight(grid.xy(i).1);
        if acc >= target {
            sea = raw[i];
            break;
        }
    }
    let lo = raw[order[0]];
    let hi = raw[*order.last().unwrap()];

    raw.iter()
        .map(|&e| {
            if e > sea {
                let t = ((e - sea) / (hi - sea).max(1e-6)) as f64;
                (t.powf(1.5) * 6500.0 + 1.0) as f32
            } else {
                let t = ((sea - e) / (sea - lo).max(1e-6)) as f64;
                -(t.powf(0.75) * 7000.0 + 1.0) as f32
            }
        })
        .collect()
}
