//! Rivers as smooth polylines, for drawing as vector lines that stay crisp at
//! any zoom (instead of blue pixels in the map texture).

use crate::World;
use crate::hydrology::NO_CELL;

/// One stretch of river between a source or confluence and the next
/// confluence, lake or sea.
#[derive(Clone, Debug)]
pub struct RiverPath {
    /// Points in cell coordinates. `x` is unwrapped (it may run past the
    /// map's edges) so the line never jumps across the map.
    pub points: Vec<[f32; 2]>,
    /// Water flow at each point (for line width).
    pub flow: Vec<f32>,
    /// Bounding box: min x, min y, max x, max y (cell coordinates, unwrapped x).
    pub bounds: [f32; 4],
    /// Largest flow along the path.
    pub max_flow: f32,
}

/// Traces every river in the world.
pub fn trace(world: &World) -> Vec<RiverPath> {
    let g = world.grid;
    let n = g.len();
    // How many river cells flow into each cell (a confluence has two or more).
    let mut inflow = vec![0u8; n];
    // Any lake or sea cell that empties into each river cell (so outflows start at the shore).
    let mut fed_by_water: Vec<u32> = vec![NO_CELL; n];
    for i in 0..n {
        let d = world.downstream[i];
        if d == NO_CELL {
            continue;
        }
        let d = d as usize;
        if world.is_river(i) {
            // Rust: saturating_add stops at 255 instead of overflowing the u8.
            inflow[d] = inflow[d].saturating_add(1);
        } else if world.is_water(i) && world.is_river(d) {
            fed_by_water[d] = i as u32;
        }
    }
    let centre = |i: usize| {
        let (x, y) = g.xy(i);
        [x as f32 + 0.5, y as f32 + 0.5]
    };
    let mut out = Vec::new();
    for start in 0..n {
        // Paths start at sources (nothing flows in) and at confluences.
        if !world.is_river(start) || inflow[start] == 1 {
            continue;
        }
        let mut pts: Vec<[f32; 2]> = Vec::new();
        let mut flow: Vec<f32> = Vec::new();
        // An outflow from a lake begins at the lake's edge.
        if fed_by_water[start] != NO_CELL {
            pts.push(centre(fed_by_water[start] as usize));
            flow.push(world.flow[start]);
        }
        pts.push(centre(start));
        flow.push(world.flow[start]);
        let mut cur = start;
        // Follow the water downhill.
        // Rust: `loop` with `break` is the idiom for "repeat until a condition inside is met".
        loop {
            let d = world.downstream[cur];
            if d == NO_CELL {
                break;
            }
            let d = d as usize;
            pts.push(centre(d));
            flow.push(world.flow[cur].max(world.flow[d].min(world.flow[cur] * 1.5)));
            // Stop at a confluence (another path starts there), or where the river reaches a lake or the sea.
            if !world.is_river(d) || inflow[d] != 1 {
                break;
            }
            cur = d;
            // Guard against cycles in malformed data.
            if pts.len() > n {
                break;
            }
        }
        if pts.len() < 2 {
            continue;
        }
        // Unwrap x so consecutive points are never more than half a map apart.
        for k in 1..pts.len() {
            let prev = pts[k - 1][0];
            let dx = g.dx(prev, pts[k][0]);
            pts[k][0] = prev + dx;
        }
        let (pts, flow) = smooth(&pts, &flow);
        // Rust: fold over the points to find the bounding box in one pass.
        let bounds = pts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        });
        let max_flow = flow.iter().cloned().fold(0.0, f32::max);
        out.push(RiverPath { points: pts, flow, bounds, max_flow });
    }
    out
}

// Chaikin corner-cutting, twice: replaces each corner with two points a quarter
// of the way along its edges, turning the cell-to-cell zigzag into a smooth curve.
// The end points are kept so paths still meet at confluences and coasts.
fn smooth(pts: &[[f32; 2]], flow: &[f32]) -> (Vec<[f32; 2]>, Vec<f32>) {
    // Rust: to_vec() copies the borrowed slices into owned Vecs we can replace in the loop.
    let (mut p, mut f) = (pts.to_vec(), flow.to_vec());
    for _ in 0..2 {
        if p.len() < 3 {
            break;
        }
        let mut np = vec![p[0]];
        let mut nf = vec![f[0]];
        // Rust: windows(2) yields overlapping pairs [a, b], [b, c], ...
        for (k, w) in p.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let q = [a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25];
            let r = [a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75];
            np.push(q);
            np.push(r);
            nf.push(f[k] * 0.75 + f[k + 1] * 0.25);
            nf.push(f[k] * 0.25 + f[k + 1] * 0.75);
        }
        // Rust: `*p.last().unwrap()` copies the final point (the slice isn't empty here).
        np.push(*p.last().unwrap());
        nf.push(*f.last().unwrap());
        p = np;
        f = nf;
    }
    (p, f)
}
