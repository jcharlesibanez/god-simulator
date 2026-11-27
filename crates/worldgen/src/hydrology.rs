//! Depression filling, lakes, drainage and rivers.

use crate::grid::Grid;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

pub const NO_CELL: u32 = u32::MAX;
/// A filled depression deeper than this (metres) becomes a lake.
const LAKE_MIN_DEPTH: f32 = 35.0;
const EPS: f32 = 0.01;

pub struct Hydrology {
    /// Water-surface / drainage elevation (depressions filled).
    pub surface: Vec<f32>,
    /// Next cell downhill, or `NO_CELL` for water.
    pub downstream: Vec<u32>,
    /// Accumulated upstream rainfall.
    pub flow: Vec<f32>,
    pub lake: Vec<bool>,
}

#[derive(PartialEq)]
struct Entry(f32, u32);
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    // Min-heap on elevation, ties broken by index for determinism.
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

pub fn compute(grid: &Grid, elevation: &[f32], moisture: &[f32]) -> Hydrology {
    let n = grid.len();
    let mut surface = elevation.to_vec();
    let mut downstream = vec![NO_CELL; n];
    let mut closed = vec![false; n];
    let mut heap = BinaryHeap::new();

    // Seed with sea cells that touch land.
    let mut any_sea = false;
    for i in 0..n {
        if elevation[i] <= 0.0 {
            any_sea = true;
            closed[i] = true;
            let mut coastal = false;
            grid.for_n8(i, |j| coastal |= elevation[j] > 0.0);
            if coastal {
                heap.push(Entry(0.0, i as u32));
            }
        }
    }
    if !any_sea {
        // Waterworld's opposite: drain to the lowest point.
        let lowest = (0..n).min_by(|&a, &b| elevation[a].total_cmp(&elevation[b])).unwrap();
        closed[lowest] = true;
        heap.push(Entry(elevation[lowest], lowest as u32));
    }

    // Priority-flood (Barnes et al. 2014, epsilon variant). Pop order is a
    // valid topological order from outlets upstream.
    let mut order = Vec::with_capacity(n);
    while let Some(Entry(level, c)) = heap.pop() {
        let c = c as usize;
        if elevation[c] > 0.0 {
            order.push(c);
        }
        grid.for_n8(c, |j| {
            if !closed[j] {
                closed[j] = true;
                downstream[j] = c as u32;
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
    let (labels, sizes) = grid.label_components(&raw_lake);
    let min_cells = (n / 50_000).max(4);
    let lake: Vec<bool> = (0..n)
        .map(|i| raw_lake[i] && sizes[labels[i] as usize] >= min_cells)
        .collect();

    // Flow accumulation, from the headwaters down.
    let mut flow = vec![0f32; n];
    for &c in order.iter().rev() {
        let y = grid.xy(c).1;
        flow[c] += moisture[c] * grid.weight(y) as f32;
        let d = downstream[c];
        if d != NO_CELL && elevation[d as usize] > 0.0 {
            flow[d as usize] += flow[c];
        }
    }

    Hydrology { surface, downstream, flow, lake }
}

/// Flow needed for a cell to show as a river; scales with resolution so the
/// same physical drainage area qualifies at every map size.
pub fn river_threshold(grid: &Grid) -> f32 {
    22.0 * (grid.len() as f32 / (1024.0 * 512.0))
}
