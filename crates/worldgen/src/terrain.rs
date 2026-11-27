//! Tectonic plates and elevation.

use crate::grid::Grid;
use crate::noise::Fbm;
use crate::rng::Rng;
// Rust: rayon is a crate for data parallelism; its prelude adds .into_par_iter() and friends. The compiler guarantees the parallel code has no data races.
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plate {
    // Plate centre as a point on the unit sphere.
    pub center: [f64; 3],
    /// Tangent velocity at the plate centre.
    pub velocity: [f64; 3],
    // Continental plates float high (land); oceanic plates sit low (sea floor).
    pub continental: bool,
    /// Size bias for the power-diagram assignment (bigger = larger plate).
    pub weight: f64,
}

// 3D dot product.
// Rust: functions without `pub` are private to this file. Arrays of Copy types are passed by value (copied), which is cheap for 3 floats.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// Scale a vector to length 1 (guarding against zero length).
fn normalize(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

// 3D vector subtraction.
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn make_plates(seed: u64, n_plates: usize, n_continents: usize) -> Vec<Plate> {
    // Salt 1 gives plates their own random stream.
    let mut rng = Rng::derive(seed, 1);
    // Need at least two plates for any boundaries to exist, and 1..=n_plates continents.
    let n_plates = n_plates.max(2);
    let n_cont = n_continents.clamp(1, n_plates);
    // Rust: build a Vec by mapping a closure over a range; `.map(|_| ...)` ignores the index.
    let mut plates: Vec<Plate> = (0..n_plates)
        .map(|_| {
            let center = rng.unit_vec3();
            // Random tangent direction: project a random vector onto the tangent plane.
            let r = rng.unit_vec3();
            // Subtract r's component along the centre direction, leaving only the sideways part.
            // Rust: a `{ ... }` block is an expression; its last line is its value, so it can be used as an argument.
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
    // Pick a random subset of plates to be continental.
    let mut order: Vec<usize> = (0..n_plates).collect();
    rng.shuffle(&mut order);
    // Rust: `&i` in the pattern copies the usize out of the &usize the iterator yields. take(n) stops after n items.
    for &i in order.iter().take(n_cont) {
        plates[i].continental = true;
    }
    plates
}

/// Assigns each cell to a plate. Positions are domain-warped by noise so plate
/// boundaries are irregular rather than straight Voronoi edges.
pub fn assign_plates(grid: &Grid, seed: u64, plates: &[Plate]) -> Vec<u16> {
    // One noise field per axis to nudge each point in 3D.
    let warp = [
        Fbm::new(seed ^ 0xA1, 4, 1.6),
        Fbm::new(seed ^ 0xB2, 4, 1.6),
        Fbm::new(seed ^ 0xC3, 4, 1.6),
    ];
    // Cells are independent, so do them in parallel.
    // Rust: into_par_iter() (below) splits the range across CPU cores; the closure must be safe to run in parallel, which the compiler checks.
    (0..grid.len())
        .into_par_iter()
        .map(|i| {
            let p = grid.unit(i);
            // Warped position, pushed back onto the sphere.
            let q = normalize([
                p[0] + 0.35 * warp[0].get(p),
                p[1] + 0.35 * warp[1].get(p),
                p[2] + 0.35 * warp[2].get(p),
            ]);
            // Pick the plate whose centre is closest (highest dot product) plus its size bias.
            let mut best = 0;
            // Rust: f64::MIN is an associated constant (the most negative finite f64).
            let mut best_score = f64::MIN;
            for (k, pl) in plates.iter().enumerate() {
                let s = dot(q, pl.center) + pl.weight;
                if s > best_score {
                    best_score = s;
                    best = k;
                }
            }
            // Rust: u16 = 16-bit unsigned. Plates are stored compactly this way, assuming fewer than 65,536 plates.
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
        // Rust: you must index with usize, so smaller integer types are converted with `as usize`.
        let pi = plate_of[i] as usize;
        // Sum and count of contributions from neighbours on other plates.
        let mut acc = 0.0;
        let mut cnt = 0;
        grid.for_n4(i, |j| {
            let pj = plate_of[j] as usize;
            // Only neighbours on a different plate make this a boundary cell.
            if pj != pi {
                // Direction between plate centres: consistent along the whole
                // boundary (local cell directions are jittery and cause streaks).
                let dir = normalize(sub(plates[pj].center, plates[pi].center));
                // Our velocity relative to theirs.
                let rel = sub(plates[pi].velocity, plates[pj].velocity);
                let conv = dot(rel, dir); // > 0: plates collide
                let ci = plates[pi].continental;
                let cj = plates[pj].continental;
                // Rust: a match on a tuple of two bools handles all four cases at once; the compiler checks none are missing.
                let u = if conv > 0.0 {
                    match (ci, cj) {
                        (true, true) => conv * 1.0,   // continental collision: high ranges
                        (true, false) => conv * 0.75, // subduction under us: coastal ranges
                        (false, true) => -conv * 0.4, // we subduct: trench
                        (false, false) => conv * 0.45, // island arcs
                    }
                } else {
                    // Plates pulling apart: how fast.
                    let d = -conv;
                    if ci { -d * 0.25 } else { d * 0.15 } // rift valley / mid-ocean ridge
                };
                acc += u;
                cnt += 1;
            }
        });
        // Average the contributions for boundary cells.
        if cnt > 0 {
            stress[i] = (acc / cnt as f64) as f32;
            is_boundary[i] = true;
        }
    }

    // Spread stress inland with a smooth falloff, carrying the nearest
    // boundary's value along with the BFS.
    // How far (in cells) boundary effects reach, scaled with map width.
    let radius = (grid.width as f32 / 45.0).max(3.0);
    let max_d = radius.ceil() as u32;
    // Distance to the nearest boundary, and that boundary's stress value.
    let mut dist = vec![u32::MAX; n];
    let mut src = vec![0f32; n];
    let mut q = VecDeque::new();
    // Seed the BFS with every boundary cell.
    for i in 0..n {
        if is_boundary[i] {
            dist[i] = 0;
            src[i] = stress[i];
            q.push_back(i);
        }
    }
    while let Some(c) = q.pop_front() {
        let d = dist[c] + 1;
        // Stop expanding past the influence radius.
        if d > max_d {
            continue;
        }
        let s = src[c];
        let pc = plate_of[c];
        grid.for_n4(c, |m| {
            // Spread only within the same plate, so each side of a boundary keeps its own value.
            if dist[m] == u32::MAX && plate_of[m] == pc {
                dist[m] = d;
                src[m] = s;
                q.push_back(m);
            }
        });
    }
    // Rust: max(0.0) on f32 is a method, since floats have no Ord trait (NaN can't be ordered).
    let mut uplift: Vec<f32> = (0..n)
        .map(|i| {
            // Cells out of reach get no uplift.
            if dist[i] == u32::MAX {
                0.0
            } else {
                // Quadratic falloff from 1 at the boundary to 0 at the radius.
                let t = (1.0 - dist[i] as f32 / radius).max(0.0);
                src[i] * t * t
            }
        })
        .collect();
    // Smooth away the stair-steps left by the BFS.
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
    // Base height: continental plates high, oceanic plates low.
    let mut base: Vec<f32> = (0..n)
        .map(|i| if plates[plate_of[i] as usize].continental { 0.45 } else { -0.45 })
        .collect();
    // Soften plate edges into continental shelves.
    let blur_r = (grid.width / 200).max(1);
    grid.blur(&mut base, blur_r, 3);

    let uplift = boundary_uplift(grid, plate_of, plates);

    // Broad shape noise for coastlines and hills, and ridged noise for mountain crests.
    let shape = Fbm::new(seed ^ 0x51, 7, 1.7);
    let ridges = Fbm::new(seed ^ 0x52, 5, 3.0);
    // Raw (unitless) height per cell.
    let raw: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|i| {
            let p = grid.unit(i);
            let u = uplift[i] as f64;
            // Positive uplift becomes ridged mountains; negative (trenches, rifts) stays smooth.
            let mountains = if u > 0.0 { u * (0.55 + 0.6 * ridges.ridged(p)) } else { u };
            (base[i] as f64 + 0.5 * mountains + 0.38 * shape.get(p)) as f32
        })
        .collect();

    // Area-weighted percentile for sea level.
    // Sort cells from lowest to highest (ties broken by index for determinism).
    let mut order: Vec<usize> = (0..n).collect();
    // Rust: sort_by takes a comparison closure returning Ordering. total_cmp orders floats totally (even NaN); .then() breaks ties.
    order.sort_by(|&a, &b| raw[a].total_cmp(&raw[b]).then(a.cmp(&b)));
    // Total planet area in cell-weight units, and the share that should be ocean.
    // Rust: sum::<f64>() uses "turbofish" syntax (::<T>) to name the result type explicitly.
    let total: f64 = (0..grid.height).map(|y| grid.weight(y)).sum::<f64>() * grid.width as f64;
    let target = total * ocean_fraction.clamp(0.02, 0.98) as f64;
    // Walk up from the lowest cell until enough area is submerged; that height is sea level.
    let mut acc = 0.0;
    let mut sea = raw[order[0]];
    for &i in &order {
        acc += grid.weight(grid.xy(i).1);
        if acc >= target {
            sea = raw[i];
            break;
        }
    }
    // Lowest and highest raw values, for rescaling to metres.
    let lo = raw[order[0]];
    // Rust: last() returns Option<&usize>; unwrap() extracts the value or panics if None. Fine here because the map is never empty. `*` dereferences.
    let hi = raw[*order.last().unwrap()];

    // Rust: |&e| destructures the &f32 reference to get a plain f32.
    raw.iter()
        .map(|&e| {
            if e > sea {
                // Land: 0..1 above sea level, curved (^1.5) so most land is lowland, peaks reach ~6.5 km.
                let t = ((e - sea) / (hi - sea).max(1e-6)) as f64;
                (t.powf(1.5) * 6500.0 + 1.0) as f32
            } else {
                // Sea: 0..1 below sea level, curved (^0.75) so the floor drops off quickly to ~7 km deep.
                let t = ((sea - e) / (sea - lo).max(1e-6)) as f64;
                -(t.powf(0.75) * 7000.0 + 1.0) as f32
            }
        })
        .collect()
}
