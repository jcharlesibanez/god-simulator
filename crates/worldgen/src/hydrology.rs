//! Depression filling, lakes, drainage and rivers.

use crate::grid::Grid;
// Rust: `std` is the standard library, always available.
use std::cmp::Ordering;
use std::collections::BinaryHeap;

// Sentinel meaning "no downstream cell" (sea, or a drainage outlet).
pub const NO_CELL: u32 = u32::MAX;
/// A filled depression deeper than this (metres) becomes a lake.
const LAKE_MIN_DEPTH: f32 = 35.0;
// Tiny slope added while filling so filled flats still drain in a definite direction.
const EPS: f32 = 0.01;

pub struct Hydrology {
    /// Water-surface / drainage elevation (depressions filled).
    pub surface: Vec<f32>,
    /// Next cell downhill, or `NO_CELL` for water.
    pub downstream: Vec<u32>,
    /// Accumulated upstream rainfall.
    pub flow: Vec<f32>,
    // True for cells under a lake.
    pub lake: Vec<bool>,
}

// Priority-queue entry: (surface elevation, cell index).
#[derive(PartialEq)]
// Rust: #[derive(PartialEq)] (above) makes == work. BinaryHeap needs Ord (total ordering), which f32 lacks because of NaN, so we implement it by hand below.
struct Entry(f32, u32);
// f32 isn't Eq by default; our comparison is total (total_cmp), so this is safe.
// Rust: `impl Trait for Type` implements an interface. Eq has no methods; it just promises == is a true equivalence.
impl Eq for Entry {}
impl PartialOrd for Entry {
    // Rust: PartialOrd must agree with Ord, so it just forwards to cmp, wrapped in Some.
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    // Min-heap on elevation, ties broken by index for determinism.
    fn cmp(&self, other: &Self) -> Ordering {
        // Comparing other-to-self reverses Rust's max-heap into a min-heap.
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

pub fn compute(grid: &Grid, elevation: &[f32], moisture: &[f32]) -> Hydrology {
    let n = grid.len();
    // Starts as raw elevation; filled pits get raised.
    let mut surface = elevation.to_vec();
    let mut downstream = vec![NO_CELL; n];
    // Cells already placed in (or popped from) the queue.
    let mut closed = vec![false; n];
    // Rust: BinaryHeap is a max-heap priority queue; our reversed Ord turns it into a min-heap.
    let mut heap = BinaryHeap::new();

    // Seed with sea cells that touch land.
    let mut any_sea = false;
    for i in 0..n {
        if elevation[i] <= 0.0 {
            any_sea = true;
            // All sea cells are closed so the flood never routes through them.
            closed[i] = true;
            // Only coastal sea cells need to be in the queue; open sea has no land to reach.
            // Rust: the closure below mutates `coastal` through a captured &mut; `|=` is OR-assign.
            let mut coastal = false;
            grid.for_n8(i, |j| coastal |= elevation[j] > 0.0);
            if coastal {
                heap.push(Entry(0.0, i as u32));
            }
        }
    }
    if !any_sea {
        // Waterworld's opposite: drain to the lowest point.
        // Rust: min_by returns Option (None for an empty range); unwrap() is safe since the map has cells.
        let lowest = (0..n).min_by(|&a, &b| elevation[a].total_cmp(&elevation[b])).unwrap();
        closed[lowest] = true;
        heap.push(Entry(elevation[lowest], lowest as u32));
    }

    // Priority-flood (Barnes et al. 2014, epsilon variant). Pop order is a
    // valid topological order from outlets upstream.
    // Rust: with_capacity reserves memory up front so pushes don't reallocate.
    let mut order = Vec::with_capacity(n);
    // Always expand from the lowest open cell, like water rising from the coast inland.
    // Rust: patterns can destructure nested values: unwrap the Option and unpack the Entry fields in one step.
    while let Some(Entry(level, c)) = heap.pop() {
        let c = c as usize;
        // Record land cells in the order they're reached.
        if elevation[c] > 0.0 {
            order.push(c);
        }
        grid.for_n8(c, |j| {
            if !closed[j] {
                closed[j] = true;
                // Water from j drains into c, the cell that reached it.
                downstream[j] = c as u32;
                // A cell lower than its outlet is in a pit: raise its surface to just above the outlet.
                let s = elevation[j].max(level + EPS);
                surface[j] = s;
                heap.push(Entry(s, j as u32));
            }
        });
    }

    // Lakes: sufficiently deep filled depressions, ignoring tiny puddles.
    let raw_lake: Vec<bool> = (0..n)
        .map(|i| elevation[i] > 0.0 && surface[i] - elevation[i] > LAKE_MIN_DEPTH)
        .collect();
    // Group candidate cells into connected lakes and drop ones smaller than ~1/50,000 of the map.
    let (labels, sizes) = grid.label_components(&raw_lake);
    let min_cells = (n / 50_000).max(4);
    let lake: Vec<bool> = (0..n)
        .map(|i| raw_lake[i] && sizes[labels[i] as usize] >= min_cells)
        .collect();

    // Flow accumulation, from the headwaters down.
    let mut flow = vec![0f32; n];
    // Reverse flood order visits every cell before the cell it drains into.
    // Rust: iterate backwards over references, copying each usize out with `&c`.
    for &c in order.iter().rev() {
        let y = grid.xy(c).1;
        // Each cell contributes its own rainfall, weighted by its true area.
        flow[c] += moisture[c] * grid.weight(y) as f32;
        // Pass everything accumulated so far downstream (stopping at the sea).
        let d = downstream[c];
        if d != NO_CELL && elevation[d as usize] > 0.0 {
            flow[d as usize] += flow[c];
        }
    }

    // Rust: build the result with field shorthand; the Vecs are moved into it (no copying).
    Hydrology { surface, downstream, flow, lake }
}

/// Flow needed for a cell to show as a river; scales with resolution so the
/// same physical drainage area qualifies at every map size.
pub fn river_threshold(grid: &Grid) -> f32 {
    // 22 is tuned for the Medium (1024×512) map.
    22.0 * (grid.len() as f32 / (1024.0 * 512.0))
}
