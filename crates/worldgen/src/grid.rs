//! Equirectangular grid geometry. Wraps east-west, clamps at the poles.

// Rust: `use` brings names into scope. serde is an external crate (library) for serialisation; crates are listed in Cargo.toml.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::f64::consts::PI;

// Planet radius used to turn grid cells into real-world areas.
// Rust: `const` is a compile-time constant; its type must be written out.
pub const EARTH_RADIUS_KM: f64 = 6371.0;

// The map is a width × height grid of cells stored row by row (row 0 = north pole).
// Rust: Copy means assignment copies the value instead of moving it (only allowed for small plain-data types). PartialEq/Eq enable ==. Serialize/Deserialize come from serde, for save files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
}

impl Grid {
    pub fn new(width: usize, height: usize) -> Self {
        Grid { width, height }
    }

    // Total number of cells.
    #[inline]
    // Rust: #[inline] (above) hints the compiler to paste a small function into its callers. Methods taking `&self` only read the struct.
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    // (x, y) → flat index into per-cell arrays.
    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    // Flat index → (x, y).
    #[inline]
    // Rust: (usize, usize) is a tuple: an anonymous group of values, returned here as a pair.
    pub fn xy(&self, i: usize) -> (usize, usize) {
        (i % self.width, i / self.width)
    }

    // Wrap any column (even negative) back onto the map, since east and west edges meet.
    #[inline]
    pub fn wrap_x(&self, x: isize) -> usize {
        // Rust: isize is the signed pointer-sized integer. rem_euclid is a modulo that's never negative (unlike %, which can be).
        x.rem_euclid(self.width as isize) as usize
    }

    /// Latitude of a row's centre, in radians (+π/2 at the top / north).
    #[inline]
    pub fn lat(&self, y: usize) -> f64 {
        // +0.5 samples the middle of the row rather than its top edge.
        PI / 2.0 - (y as f64 + 0.5) / self.height as f64 * PI
    }

    /// Longitude of a column's centre, in radians (−π at the left edge).
    #[inline]
    pub fn lon(&self, x: usize) -> f64 {
        (x as f64 + 0.5) / self.width as f64 * 2.0 * PI - PI
    }

    pub fn lat_deg(&self, y: usize) -> f64 {
        self.lat(y).to_degrees()
    }

    /// Position of a cell on the unit sphere.
    #[inline]
    pub fn unit(&self, i: usize) -> [f64; 3] {
        let (x, y) = self.xy(i);
        // Rust: destructuring — unpack a tuple into separate variables in one `let`.
        let (lat, lon) = (self.lat(y), self.lon(x));
        // Standard spherical → Cartesian conversion (z points to the north pole).
        [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]
    }

    /// Relative area of a cell in row `y` (1.0 at the equator).
    #[inline]
    pub fn weight(&self, y: usize) -> f64 {
        // Rows get narrower toward the poles in proportion to cos(latitude).
        self.lat(y).cos()
    }

    pub fn cell_area_km2(&self, y: usize) -> f64 {
        // Angular width and height of one cell.
        let dlon = 2.0 * PI / self.width as f64;
        let dlat = PI / self.height as f64;
        // Area of a small patch on a sphere: R² · Δlon · Δlat · cos(lat).
        EARTH_RADIUS_KM * EARTH_RADIUS_KM * dlon * dlat * self.weight(y)
    }

    /// Shortest signed horizontal offset from `a` to `b`, accounting for wrap.
    #[inline]
    pub fn dx(&self, a: f32, b: f32) -> f32 {
        let w = self.width as f32;
        let mut d = b - a;
        // If the direct offset is more than half the map, going around the other way is shorter.
        if d > w / 2.0 {
            d -= w;
        } else if d < -w / 2.0 {
            d += w;
        }
        d
    }

    /// Calls `f` for each 4-connected neighbour.
    #[inline]
    // Rust: `impl FnMut(usize)` accepts any closure (anonymous function) taking a usize. FnMut means the closure may modify variables it captured, so `f` itself must be `mut`.
    pub fn for_n4(&self, i: usize, mut f: impl FnMut(usize)) {
        let (x, y) = self.xy(i);
        let w = self.width;
        // West and east always exist because the map wraps (+w avoids underflow at x = 0).
        f(self.idx((x + w - 1) % w, y));
        f(self.idx((x + 1) % w, y));
        // North, unless we're on the top row.
        if y > 0 {
            f(i - w);
        }
        // South, unless we're on the bottom row.
        if y + 1 < self.height {
            f(i + w);
        }
    }

    /// Calls `f` for each 8-connected neighbour.
    #[inline]
    pub fn for_n8(&self, i: usize, mut f: impl FnMut(usize)) {
        let (x, y) = self.xy(i);
        let w = self.width;
        // Wrapped left and right columns.
        let xl = (x + w - 1) % w;
        let xr = (x + 1) % w;
        // Same row: west and east.
        f(self.idx(xl, y));
        f(self.idx(xr, y));
        // The three cells above, if there's a row above.
        if y > 0 {
            f(self.idx(xl, y - 1));
            f(self.idx(x, y - 1));
            f(self.idx(xr, y - 1));
        }
        // The three cells below, if there's a row below.
        if y + 1 < self.height {
            f(self.idx(xl, y + 1));
            f(self.idx(x, y + 1));
            f(self.idx(xr, y + 1));
        }
    }

    /// Labels 4-connected components of cells where `mask` is true.
    /// Returns (label per cell, `u32::MAX` outside the mask; size of each component).
    // Rust: &[bool] borrows a slice without taking ownership — the caller keeps their data. Vec<T> is a growable heap array that this function creates and hands (moves) to the caller.
    pub fn label_components(&self, mask: &[bool]) -> (Vec<u32>, Vec<usize>) {
        // u32::MAX means "not labelled yet" (or outside the mask).
        // Rust: vec![value; n] makes a Vec of n copies. The `!` marks a macro: code that generates code at compile time.
        let mut labels = vec![u32::MAX; self.len()];
        let mut sizes = Vec::new();
        // Rust: VecDeque is a double-ended queue. Its element type isn't written: the compiler infers it from later use (push_back(start) → usize).
        let mut queue = VecDeque::new();
        for start in 0..self.len() {
            // Skip cells outside the mask or already claimed by an earlier component.
            if !mask[start] || labels[start] != u32::MAX {
                continue;
            }
            // New component: its label is the next index in `sizes`.
            let label = sizes.len() as u32;
            let mut size = 0;
            labels[start] = label;
            queue.push_back(start);
            // Breadth-first flood fill from this seed cell.
            // Rust: pop_front returns Option<usize>: Some(value) or None when empty. `while let` loops as long as the pattern matches, unpacking the value into c.
            while let Some(c) = queue.pop_front() {
                size += 1;
                // Rust: |n| { ... } is a closure. It captures `mask`, `labels` and `queue` from the surrounding function by reference, so it can modify them.
                self.for_n4(c, |n| {
                    // Label unvisited in-mask neighbours when queued so they're never queued twice.
                    if mask[n] && labels[n] == u32::MAX {
                        labels[n] = label;
                        queue.push_back(n);
                    }
                });
            }
            sizes.push(size);
        }
        (labels, sizes)
    }

    /// Wrap-aware separable box blur. The horizontal radius widens towards the
    /// poles so the blur is roughly isotropic on the sphere.
    // Rust: `field: &mut [f32]` lets us modify the caller's data in place without copying it.
    pub fn blur(&self, field: &mut [f32], radius: usize, passes: usize) {
        if radius == 0 {
            return;
        }
        let (w, h) = (self.width, self.height);
        // Scratch buffer holding the horizontal pass's output.
        let mut tmp = vec![0f32; field.len()];
        // Repeated box blurs approximate a Gaussian.
        // Rust: `_` is a throwaway name for a value we don't use.
        for _ in 0..passes {
            // Horizontal.
            for y in 0..h {
                // Near the poles a cell covers less ground, so blur across more cells (capped at half the map).
                let rx = ((radius as f64 / self.weight(y).max(0.15)) as usize).min(w / 2).max(1);
                // Rust: indexing with a range gives a sub-slice. Indexing is bounds-checked: going out of range panics (crashes) instead of reading garbage memory.
                let row = &field[y * w..(y + 1) * w];
                // Prime the running sum with the window centred on x = 0 (wrapping left of the edge).
                // Rust: `: f64` is an explicit type annotation; usually it's inferred, but here we want f64 precision.
                let mut sum: f64 = 0.0;
                for k in 0..=2 * rx {
                    sum += row[(k + w - rx % w) % w] as f64;
                }
                let n = (2 * rx + 1) as f64;
                for x in 0..w {
                    // Write the window's average...
                    tmp[y * w + x] = (sum / n) as f32;
                    // ...then slide it right: drop the leftmost cell, add the next one on the right.
                    let out = (x + w - rx % w) % w;
                    let inn = (x + rx + 1) % w;
                    sum += row[inn] as f64 - row[out] as f64;
                }
            }
            // Vertical (clamped).
            for x in 0..w {
                for y in 0..h {
                    // Window rows, clipped at the poles rather than wrapped.
                    // Rust: saturating_sub stops at 0 instead of underflowing (usize can't go negative).
                    let y0 = y.saturating_sub(radius);
                    let y1 = (y + radius).min(h - 1);
                    // Average the horizontally blurred values in the window.
                    let mut s = 0.0f64;
                    for yy in y0..=y1 {
                        s += tmp[yy * w + x] as f64;
                    }
                    field[y * w + x] = (s / (y1 - y0 + 1) as f64) as f32;
                }
            }
        }
    }

    /// Multi-source BFS distance (in 4-connected steps) from every cell where
    /// `source` is true. Cells where `passable` is false are never entered.
    pub fn distance_from(&self, source: &[bool], passable: &[bool]) -> Vec<u32> {
        // u32::MAX = unreachable / not yet visited.
        let mut dist = vec![u32::MAX; self.len()];
        let mut queue = VecDeque::new();
        // Every source cell starts at distance 0.
        for i in 0..self.len() {
            if source[i] {
                dist[i] = 0;
                queue.push_back(i);
            }
        }
        // BFS visits cells in order of distance, so the first time a cell is reached is its shortest path.
        while let Some(c) = queue.pop_front() {
            let d = dist[c] + 1;
            self.for_n4(c, |n| {
                if passable[n] && dist[n] == u32::MAX {
                    dist[n] = d;
                    queue.push_back(n);
                }
            });
        }
        dist
    }
}

// Rust: #[cfg(test)] compiles this module only for `cargo test`. Tests live next to the code they test.
#[cfg(test)]
mod tests {
    // Rust: `super` is the parent module; `*` imports everything from it.
    use super::*;

    #[test]
    // Rust: #[test] marks a test function; assert!/assert_eq! panic (fail the test) when the condition is false.
    fn wrap_neighbours() {
        let g = Grid::new(8, 4);
        // Rust: an empty Vec; its element type is inferred from what we push.
        let mut n = vec![];
        // A cell on the left edge should see the right edge as its west neighbour.
        g.for_n4(g.idx(0, 1), |i| n.push(g.xy(i)));
        assert!(n.contains(&(7, 1)));
        assert!(n.contains(&(1, 1)));
        assert_eq!(n.len(), 4);
        // A top-row cell has no row above, so only 5 of its 8 neighbours exist.
        let mut top = vec![];
        g.for_n8(g.idx(3, 0), |i| top.push(i));
        assert_eq!(top.len(), 5);
    }

    #[test]
    fn dx_wraps() {
        let g = Grid::new(100, 50);
        // 98 → 2 is 4 steps east across the seam, not 96 steps west.
        assert_eq!(g.dx(98.0, 2.0), 4.0);
        assert_eq!(g.dx(2.0, 98.0), -4.0);
    }

    #[test]
    fn blur_preserves_constant() {
        let g = Grid::new(32, 16);
        let mut f = vec![3.0f32; g.len()];
        g.blur(&mut f, 3, 2);
        // Blurring a flat field must leave it flat (checks the sliding window has no off-by-one).
        assert!(f.iter().all(|v| (v - 3.0).abs() < 1e-4));
    }
}
