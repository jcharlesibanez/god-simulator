//! Curved label paths: for each named feature, a gentle curve through its
//! body that the name can be written along, the way atlases bend a sea's
//! name to follow its shape.
//!
//! Method: find the feature's long axis (principal component analysis of its
//! cells), slice the feature across that axis, take the middle of the piece
//! of each slice that connects to the label's anchor, and fit a parabola
//! through those midpoints.

use crate::World;
use crate::features::FeatureKind;

/// A curve to write a feature's name along.
#[derive(Clone, Debug)]
pub struct LabelPath {
    /// Points in cell coordinates, west to east. `x` is unwrapped around the
    /// feature's anchor (it may run past the map's edges).
    pub points: Vec<[f32; 2]>,
    /// Length of the curve in cells.
    pub length: f32,
    /// Typical width of the feature across the curve, in cells (how tall the text may be).
    pub thickness: f32,
}

// Steepest the text may slope, so names stay readable (radians, about 60°).
const MAX_TILT: f32 = 1.05;

/// One label path per feature (indexed by feature id); None for features too
/// small to need one.
pub fn label_paths(world: &World) -> Vec<Option<LabelPath>> {
    let g = world.grid;
    // Cells of each feature.
    // Rust: vec![Vec::new(); n] makes n empty Vecs; each feature's cells are pushed into its own.
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); world.features.len()];
    for (i, &f) in world.feature_of.iter().enumerate() {
        if let Some(list) = cells.get_mut(f as usize) {
            list.push(i as u32);
        }
    }
    world
        .features
        .iter()
        .zip(cells)
        .map(|(f, list)| {
            // Oceans are huge and may wrap; only their part near the anchor matters for the label.
            let (rx, ry) = match f.kind {
                FeatureKind::Ocean => (g.width as f32 / 6.0, g.height as f32 / 5.0),
                _ => (g.width as f32 / 4.0, g.height as f32 / 2.0),
            };
            let anchor = [f.anchor.0 as f32 + 0.5, f.anchor.1 as f32 + 0.5];
            // Rust: filter_map keeps only the Some results: cells inside the window, as unwrapped points.
            let pts: Vec<[f32; 2]> = list
                .iter()
                .filter_map(|&i| {
                    let (x, y) = g.xy(i as usize);
                    let dx = g.dx(anchor[0], x as f32 + 0.5);
                    let dy = y as f32 + 0.5 - anchor[1];
                    (dx.abs() <= rx && dy.abs() <= ry).then_some([anchor[0] + dx, y as f32 + 0.5])
                })
                .collect();
            fit(&pts, anchor)
        })
        .collect()
}

/// Fits a label curve through the cells `pts` of one area (a feature, or a
/// polity's territory), passing near `anchor`. Points are cell centres, with
/// `x` unwrapped around the anchor.
pub fn fit(pts: &[[f32; 2]], anchor: [f32; 2]) -> Option<LabelPath> {
    if pts.len() < 12 {
        return None;
    }
    let n = pts.len() as f32;
    // Mean and covariance of the cell positions.
    let (mx, my) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p[0], a.1 + p[1]));
    let (mx, my) = (mx / n, my / n);
    let (mut cxx, mut cyy, mut cxy) = (0.0f32, 0.0f32, 0.0f32);
    for p in pts {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        cxx += dx * dx;
        cyy += dy * dy;
        cxy += dx * dy;
    }
    // Angle of the long axis (the covariance's main eigenvector), limited so text isn't too steep.
    let theta = (0.5 * (2.0 * cxy).atan2(cxx - cyy)).clamp(-0.9 * MAX_TILT, 0.9 * MAX_TILT);
    let (ax, ay) = (theta.cos(), theta.sin());
    // Coordinates along the axis (u) and across it (v), measured from the anchor.
    let to_uv = |p: [f32; 2]| {
        let (dx, dy) = (p[0] - anchor[0], p[1] - anchor[1]);
        (dx * ax + dy * ay, -dx * ay + dy * ax)
    };
    let mut uv: Vec<(f32, f32)> = pts.iter().map(|&p| to_uv(p)).collect();
    // Rust: sort_by with total_cmp because f32 has no built-in total order (NaN).
    uv.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Ignore the extreme 3% at each end (stray peninsulas and bays).
    let lo = uv[(uv.len() as f32 * 0.03) as usize].0;
    let hi = uv[((uv.len() as f32 * 0.97) as usize).min(uv.len() - 1)].0;
    if hi - lo < 4.0 {
        return None;
    }
    let bins = ((hi - lo) / 1.5).clamp(6.0, 40.0) as usize;
    let bw = (hi - lo) / bins as f32;
    // v values per slice.
    let mut slices: Vec<Vec<f32>> = vec![Vec::new(); bins];
    for &(u, v) in &uv {
        if u >= lo && u < hi {
            slices[(((u - lo) / bw) as usize).min(bins - 1)].push(v);
        }
    }
    // Split each slice into contiguous runs (lo, hi): a feature can cross a slice several times.
    let runs: Vec<Vec<(f32, f32)>> = slices
        .iter_mut()
        .map(|s| {
            s.sort_by(|a, b| a.total_cmp(b));
            let mut out: Vec<(f32, f32)> = Vec::new();
            for &v in s.iter() {
                // Rust: last_mut() gives a mutable reference to the final run, so we can extend it in place.
                match out.last_mut() {
                    Some(r) if v - r.1 <= 1.6 => r.1 = v,
                    _ => out.push((v, v)),
                }
            }
            out
        })
        .collect();
    // Start at the anchor's slice, in the run nearest the anchor (v = 0), then walk outward
    // both ways, each time taking the run that continues smoothly from the last one.
    let start = (((0.0 - lo) / bw) as usize).min(bins - 1);
    let pick = |rs: &[(f32, f32)], near: f32| -> Option<(f32, f32)> {
        rs.iter().copied().min_by(|a, b| ((a.0 + a.1) / 2.0 - near).abs().total_cmp(&((b.0 + b.1) / 2.0 - near).abs()))
    };
    let first = pick(&runs[start], 0.0)?;
    let base_w = first.1 - first.0 + 1.0;
    // (u at slice centre, v at run centre, run width)
    let mut chosen: Vec<(f32, f32, f32)> = vec![(lo + (start as f32 + 0.5) * bw, (first.0 + first.1) / 2.0, base_w)];
    // Rust: an array of two step directions; `for dir in [-1, 1]` walks west, then east.
    for dir in [-1isize, 1] {
        let mut prev = (first.0 + first.1) / 2.0;
        let mut b = start as isize + dir;
        while b >= 0 && (b as usize) < bins {
            let Some(r) = pick(&runs[b as usize], prev) else { break };
            let c = (r.0 + r.1) / 2.0;
            let wdt = r.1 - r.0 + 1.0;
            // Stop where the feature pinches off or the centre line jumps to another arm.
            if wdt < 0.3 * base_w || (c - prev).abs() > (0.6 * wdt).max(2.5) {
                break;
            }
            chosen.push((lo + (b as f32 + 0.5) * bw, c, wdt));
            prev = c;
            b += dir;
        }
    }
    chosen.sort_by(|a, b| a.0.total_cmp(&b.0));
    let u0 = chosen.first()?.0 - bw / 2.0;
    let u1 = chosen.last()?.0 + bw / 2.0;
    // Trim the ends a little so the text doesn't run into the coast.
    let pad = (u1 - u0) * 0.08;
    let (u0, u1) = (u0 + pad, u1 - pad);
    let span = u1 - u0;
    if span < 3.0 {
        return None;
    }
    // Fit v = a·u² + b·u + c (weighted by width), or a straight line through few points.
    let (a, b, c) = if chosen.len() >= 3 { quad_fit(&chosen) } else { (0.0, 0.0, chosen[0].1) };
    // Limit the bend: the curve may sag at most 12% of its length.
    let max_a = 0.12 * span / (span / 2.0).powi(2);
    let (mut a, mut b) = (a.clamp(-max_a, max_a), b);
    // Keep the text readable along its whole length: the axis tilt plus the curve's own
    // slope may not exceed MAX_TILT anywhere. Flatten the curve until that holds.
    // Rust: a closure returning the steepest angle (from horizontal) along the curve.
    let steepest = |a: f32, b: f32| (theta + (2.0 * a * u0 + b).atan()).abs().max((theta + (2.0 * a * u1 + b).atan()).abs());
    for _ in 0..12 {
        if steepest(a, b) <= MAX_TILT {
            break;
        }
        a *= 0.75;
        b *= 0.75;
    }
    // Rust: `{ ... }` blocks are expressions; here the median width is computed in its own scope.
    let thickness = {
        let mut w: Vec<f32> = chosen.iter().map(|c| c.2).collect();
        w.sort_by(|x, y| x.total_cmp(y));
        w[w.len() / 2]
    };
    // Sample the curve back in map coordinates.
    let steps = 32;
    let points: Vec<[f32; 2]> = (0..=steps)
        .map(|k| {
            let u = u0 + span * k as f32 / steps as f32;
            let v = a * u * u + b * u + c;
            [anchor[0] + u * ax - v * ay, anchor[1] + u * ay + v * ax]
        })
        .collect();
    // Rust: windows(2) over the points gives each segment; summing their lengths gives the curve length.
    let length = points.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
    Some(LabelPath { points, length, thickness })
}

// Weighted least-squares parabola through (u, v) with weights w. Returns (a, b, c).
fn quad_fit(p: &[(f32, f32, f32)]) -> (f32, f32, f32) {
    // Normal equations for v ≈ a·u² + b·u + c, accumulated in f64 for precision.
    let mut s = [0.0f64; 5]; // Σw·u^k for k = 0..4
    let mut t = [0.0f64; 3]; // Σw·v·u^k for k = 0..2
    for &(u, v, w) in p {
        let (u, v, w) = (u as f64, v as f64, w as f64);
        let mut uk = 1.0;
        for k in 0..5 {
            s[k] += w * uk;
            if k < 3 {
                t[k] += w * v * uk;
            }
            uk *= u;
        }
    }
    // Solve the 3×3 system [[s4 s3 s2] [s3 s2 s1] [s2 s1 s0]] · [a b c] = [t2 t1 t0] by Cramer's rule.
    let m = [[s[4], s[3], s[2]], [s[3], s[2], s[1]], [s[2], s[1], s[0]]];
    let r = [t[2], t[1], t[0]];
    // Rust: a nested fn can't capture variables, so the determinant takes its matrix as an argument.
    fn det(m: &[[f64; 3]; 3]) -> f64 {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
    let d = det(&m);
    if d.abs() < 1e-9 {
        // Degenerate (all slices in a line): flat curve through the weighted mean.
        return (0.0, 0.0, (t[0] / s[0].max(1e-9)) as f32);
    }
    let col = |k: usize| {
        let mut mm = m;
        for row in 0..3 {
            mm[row][k] = r[row];
        }
        det(&mm) / d
    };
    (col(0) as f32, col(1) as f32, col(2) as f32)
}
