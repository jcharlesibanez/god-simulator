//! Temperature and moisture.

use crate::grid::Grid;
use crate::noise::Fbm;
use rayon::prelude::*;

/// Mean annual temperature in °C.
// Rust: `&[f32]` parameters accept a borrowed Vec<f32> too — &Vec<f32> converts automatically ("deref coercion").
pub fn temperature(grid: &Grid, seed: u64, elevation: &[f32], offset: f32) -> Vec<f32> {
    // Low-frequency noise for regional warm and cool patches.
    let wobble = Fbm::new(seed ^ 0x7E, 4, 2.5);
    (0..grid.len())
        .into_par_iter()
        .map(|i| {
            // Rust: `_` in a pattern ignores that part of the tuple.
            let (_, y) = grid.xy(i);
            // 0 at the equator, 1 at the poles.
            let lat = grid.lat_deg(y).abs() / 90.0;
            // ~29 °C at the equator falling to ~-23 °C at the poles; the 1.6 power keeps the tropics broad.
            // Rust: float literals like 29.0 are f64 unless context says otherwise; powf is float exponentiation.
            let mut t = 29.0 - 52.0 * lat.powf(1.6);
            let e = elevation[i] as f64;
            if e > 0.0 {
                // Standard lapse rate: 6.5 °C colder per km of altitude.
                t -= 6.5 * e / 1000.0;
            } else {
                // Oceans moderate extremes.
                t = t * 0.9 + 1.5;
            }
            // Add up to ±2.5 °C of regional variation.
            t += 2.5 * wobble.get(grid.unit(i));
            // Apply the player's global warming/cooling setting.
            // Rust: the closure's last expression (no `;`) is what map produces for each cell.
            (t as f32) + offset
        })
        .collect()
}

/// Prevailing wind direction in x for a latitude: -1 = blowing west
/// (trade winds / polar easterlies), +1 = blowing east (westerlies).
fn wind_dir(lat_deg: f64) -> isize {
    let a = lat_deg.abs();
    // Rust: ranges are values too, with methods like contains().
    if (30.0..60.0).contains(&a) { 1 } else { -1 }
}

/// Large-scale circulation: wet ITCZ, dry subtropical highs, wet polar front.
fn latitude_factor(lat_deg: f64) -> f64 {
    let a = lat_deg.abs();
    // Gaussian bump centred at latitude c with width w.
    // Rust: a closure with typed parameters, used as a little local helper function.
    let g = |c: f64, w: f64| (-((a - c) / w).powi(2)).exp();
    // Baseline, plus wet equator, minus dry ~27° desert belt, plus wet ~55°, minus dry poles; floor at 0.12.
    (0.65 + 0.9 * g(0.0, 11.0) - 0.5 * g(27.0, 8.0) + 0.35 * g(55.0, 12.0) - 0.25 * g(85.0, 12.0))
        .max(0.12)
}

/// Relative moisture in [0, 1] (1.0 over water).
pub fn moisture(grid: &Grid, seed: u64, elevation: &[f32], temperature: &[f32]) -> Vec<f32> {
    let (w, h) = (grid.width, grid.height);
    let mut precip = vec![0f32; grid.len()];
    // Each row is simulated independently (in parallel): an air mass blown around the latitude line.
    precip
        // Rust: par_chunks_mut splits the Vec into non-overlapping mutable row slices processed in parallel. Each thread gets exclusive access to its own row, so this is safe.
        .par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, row_out)| {
            let lat = grid.lat_deg(y);
            let dir = wind_dir(lat);
            let lf = latitude_factor(lat);
            // m = moisture the air is carrying; prev_e = elevation of the previous cell.
            let mut m = 0.0f64;
            let mut prev_e = 0.0f64;
            // Two laps around the planet: the first warms up the air mass.
            for step in 0..2 * w {
                // Walk in the wind direction, wrapping around the map.
                let x = grid.wrap_x(step as isize * dir);
                let i = y * w + x;
                let e = elevation[i] as f64;
                let t = temperature[i] as f64;
                // Precipitation dropped at this cell.
                // Rust: a variable can be declared first and assigned once later; the compiler checks every branch assigns it before use.
                let p;
                if e <= 0.0 {
                    // Over water: warm air can hold more moisture; the air relaxes toward that capacity.
                    let cap = ((t + 12.0) / 40.0).clamp(0.08, 1.0);
                    m += (cap - m) * 0.08;
                    p = cap * 0.3;
                    prev_e = 0.0;
                } else {
                    // Over land: rain out a little each step, much more when air is forced uphill.
                    let rise = (e - prev_e).max(0.0);
                    let rate = (0.012 + rise * 0.0009).min(0.85);
                    p = m * rate;
                    m -= p;
                    // Evapotranspiration recycles part of the rain.
                    m += p * 0.5;
                    prev_e = e;
                }
                // Only record the second lap, once the air mass has settled.
                if step >= w {
                    // Cold air drops less; scale by circulation band and temperature.
                    let cold = ((t + 15.0) / 35.0).clamp(0.15, 1.0);
                    row_out[x] = (p * lf * cold) as f32;
                }
            }
        });

    // Meridional mixing: a normalised convolution over land only, so the
    // (meaningless) values over the sea don't bleed a wet ring onto coasts.
    // 1 on land, 0 at sea.
    let mut mask: Vec<f32> = elevation.iter().map(|&e| if e > 0.0 { 1.0 } else { 0.0 }).collect();
    // Zero out sea values before blurring.
    for i in 0..precip.len() {
        precip[i] *= mask[i];
    }
    // Blur both precipitation and the mask by the same amount.
    let r = (h / 128).max(1);
    grid.blur(&mut precip, r, 3);
    grid.blur(&mut mask, r, 3);
    // Regional variation breaks up the straight edges left by wind bands and
    // box blurs.
    let wobble = Fbm::new(seed ^ 0x3A, 5, 3.0);
    // Rust: par_iter_mut gives &mut f32 to each element in parallel; `*p /= ...` modifies through the reference.
    precip.par_iter_mut().enumerate().for_each(|(i, p)| {
        // Dividing by the blurred mask gives an average over land cells only.
        if mask[i] > 1e-4 {
            *p /= mask[i];
        }
        // Multiply by noise (±45%, never below 10%).
        *p *= (1.0 + 0.45 * wobble.get(grid.unit(i))).max(0.1) as f32;
    });

    // Normalise land precipitation against its 92nd percentile.
    let mut land: Vec<f32> = (0..grid.len())
        .filter(|&i| elevation[i] > 0.0)
        .map(|i| precip[i])
        .collect();
    // Rust: select_nth_unstable_by returns a tuple of three parts; we keep the middle one, a &mut f32 (v.max auto-dereferences it).
    let scale = if land.is_empty() {
        1.0
    } else {
        // Index of the 92nd percentile; select_nth finds it without fully sorting.
        let k = ((land.len() as f64 * 0.92) as usize).min(land.len() - 1);
        let (_, v, _) = land.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
        v.max(1e-6)
    };
    (0..grid.len())
        .map(|i| {
            // Water cells are fully wet by definition.
            if elevation[i] <= 0.0 {
                1.0
            } else {
                // The wettest 8% of land saturates at 1.0.
                (precip[i] / scale).clamp(0.0, 1.0)
            }
        })
        .collect()
}
