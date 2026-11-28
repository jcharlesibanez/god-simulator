//! Territory at map resolution, for the political map.
//!
//! The simulation knows which polity rules each *region*. To draw borders
//! that look like an atlas's, territory is worked out cell by cell instead:
//! every region a polity holds is a seat of its power (its town, or the best
//! spot in the countryside), and each land cell goes to the nearest seat by
//! travel effort, within that seat's reach. Mountains and deserts are hard
//! going and great rivers are hard to cross, so borders run along ranges and
//! rivers, and unclaimed wilds open up between distant realms.
//!
//! This is costly at map resolution, so the game runs it in the background
//! from a [`Seeds`] snapshot and a [`CostMap`] built once per world.

use crate::polity::PALETTE;
use crate::{Civ, NONE};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::Arc;
use worldgen::labels::LabelPath;
use worldgen::{Biome, Grid, World};

/// Travel effort for every cell (0 = impassable: sea, lakes, ice): 10 for easy
/// flat ground, more for hills, mountains, forests and deserts.
#[derive(Clone)]
pub struct CostMap {
    pub grid: Grid,
    pub cost: Vec<u8>,
    /// Extra effort to step into a cell (crossing a great river).
    pub enter: Vec<u8>,
    /// The region each cell counts as part of, with region edges wiggled by
    /// noise (so frontiers aren't straight lines along the region grid).
    pub region: Vec<u16>,
}

impl CostMap {
    pub fn new(world: &World) -> CostMap {
        let g = world.grid;
        let thr = world.river_threshold;
        let mut cost = vec![0u8; g.len()];
        let mut enter = vec![0u8; g.len()];
        // Wiggled regions: look the region up a little way off, in a direction set by smooth noise.
        let c = (g.width / life::env::RW).max(1) as f32;
        let warp = worldgen::render::Warp::new(world);
        let region: Vec<u16> = (0..g.len())
            .map(|i| {
                let (x, y) = g.xy(i);
                let (du, dv) = warp.at(x, y, 1, &g);
                let fx = x as f32 + 0.5 + du * 2.2 * c / 4.0;
                let fy = (y as f32 + 0.5 + dv * 2.2 * c / 4.0).clamp(0.0, g.height as f32 - 0.01);
                let rx = (fx / c).floor() as isize;
                let ry = ((fy / c).floor() as usize).min(life::env::RH - 1);
                life::env::ridx(rx, ry) as u16
            })
            .collect();
        for i in 0..g.len() {
            if world.is_water(i) || world.biome[i] == Biome::IceCap {
                continue;
            }
            let e = world.elevation[i];
            let mut c = 10.0 + (e / 400.0).powi(2).min(60.0);
            c += match world.biome[i] {
                Biome::Desert => 6.0,
                Biome::TropicalRainforest | Biome::TemperateRainforest => 5.0,
                Biome::Alpine | Biome::Tundra => 4.0,
                Biome::Taiga | Biome::TemperateForest | Biome::TropicalSeasonalForest => 2.0,
                _ => 0.0,
            };
            // Rust: `as u8` saturates floats above 255 to 255 (and the clamp makes that explicit).
            cost[i] = c.clamp(1.0, 255.0) as u8;
            if world.flow[i] >= thr * 6.0 {
                // The bigger the river, the harder to cross.
                enter[i] = (12.0 + 8.0 * (world.flow[i] / (thr * 6.0)).ln()).clamp(0.0, 60.0) as u8;
            }
        }
        CostMap { grid: g, cost, enter, region }
    }
}

/// A snapshot of what territory is computed from (cheap to take each time
/// borders change).
#[derive(Clone)]
pub struct Seeds {
    /// (world cell, polity id, reach in units of travel effort).
    pub seats: Vec<(u32, u32, u32)>,
    /// Who rules each region (the polity's own land is always its own).
    pub region_owner: Vec<u32>,
    /// Colour each polity would like (indexed by polity id).
    pub wanted: Vec<[u8; 3]>,
    pub version: u64,
}

/// Territory cell by cell, with display colours and label curves.
pub struct Territory {
    pub owner: Vec<u32>,
    /// Display colour per polity, chosen so neighbours differ.
    pub colors: Vec<[u8; 3]>,
    /// A curve to write each polity's name along, and how much room it has.
    pub labels: Vec<Option<LabelPath>>,
    pub version: u64,
}

impl Civ {
    /// Where each polity's power sits, for [`compute`]. `cell` is the world's cells per region side.
    pub fn seeds(&self, cell: usize) -> Seeds {
        let mut seats = Vec::new();
        // A region's width in travel effort (an ordinary cell costs 10 to 20 to cross).
        let unit = (cell * 17) as f32;
        for r in 0..life::env::COUNT {
            let o = self.owner[r];
            if o == NONE {
                continue;
            }
            let sid = self.settlement_of[r];
            let (at, reach) = if sid != NONE {
                let s = &self.settlements[sid as usize];
                let size = (s.pop / 1000.0).max(1.0).log10();
                let capital = self.polities[o as usize].capital == sid;
                (s.cell, unit * (1.0 + 0.25 * size) * if capital { 1.25 } else { 1.0 })
            } else {
                (self.land.site[r], unit * 0.85)
            };
            if at != crate::land::NO_CELL {
                seats.push((at, o, reach as u32));
            }
        }
        Seeds { seats, region_owner: self.owner.clone(), wanted: self.polities.iter().map(|p| p.color).collect(), version: self.borders }
    }
}

/// Works out territory (see the module notes). Runs in the background.
pub fn compute(costs: &Arc<CostMap>, seeds: &Seeds) -> Territory {
    let g = costs.grid;
    let n = g.len();
    let mut owner = vec![NONE; n];
    let mut best = vec![u32::MAX; n];
    // Rust: BinaryHeap is a max-heap; wrapping entries in Reverse makes it pop the smallest cost first (Dijkstra's algorithm).
    let mut heap: BinaryHeap<Reverse<(u32, u32, u32)>> = BinaryHeap::new();
    for (k, &(cell, _, _)) in seeds.seats.iter().enumerate() {
        let c = cell as usize;
        if c < n && costs.cost[c] > 0 && best[c] > 0 {
            best[c] = 0;
            heap.push(Reverse((0, cell, k as u32)));
        }
    }
    let (w, h) = (g.width, g.height);
    while let Some(Reverse((d, cell, k))) = heap.pop() {
        let c = cell as usize;
        if d > best[c] || owner[c] != NONE {
            continue;
        }
        let (_, polity, reach) = seeds.seats[k as usize];
        owner[c] = polity;
        let (x, y) = g.xy(c);
        // Eight neighbours; diagonal steps cost √2 as much, which keeps shapes round.
        for (dx, dy, diag) in [(-1i32, 0i32, false), (1, 0, false), (0, -1, false), (0, 1, false), (-1, -1, true), (1, -1, true), (-1, 1, true), (1, 1, true)] {
            let ny = y as i32 + dy;
            if ny < 0 || ny >= h as i32 {
                continue;
            }
            let m = ny as usize * w + (x as i32 + dx).rem_euclid(w as i32) as usize;
            let step = costs.cost[m] as u32;
            if step == 0 || owner[m] != NONE {
                continue;
            }
            let base = (step + costs.cost[c] as u32) / 2;
            let nd = d + if diag { base * 141 / 100 } else { base } + costs.enter[m] as u32;
            // A polity's own regions are all its own; it may spill a little way into unclaimed land,
            // and contest land near its seats with a neighbour (nearest seat wins).
            let ro = seeds.region_owner.get(costs.region[m] as usize).copied().unwrap_or(NONE);
            let allowed = if ro == polity { true } else if ro == NONE { nd <= reach / 3 } else { nd <= reach / 2 };
            if allowed && nd < best[m] {
                best[m] = nd;
                heap.push(Reverse((nd, m as u32, k)));
            }
        }
    }
    let colors = colour_apart(&g, &owner, &seeds.wanted);
    let labels = label_curves(&g, &owner, seeds.wanted.len());
    Territory { owner, colors, labels, version: seeds.version }
}

/// Picks display colours so that bordering polities never share one.
fn colour_apart(g: &Grid, owner: &[u32], wanted: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let np = wanted.len();
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); np];
    let mut area = vec![0u32; np];
    for i in 0..g.len() {
        let a = owner[i];
        if a == NONE {
            continue;
        }
        area[a as usize] += 1;
        // Rust: checking only east and south neighbours finds every touching pair once.
        let (x, y) = g.xy(i);
        let mut check = |j: usize| {
            let b = owner[j];
            if b != NONE && b != a {
                if !neighbours[a as usize].contains(&b) {
                    neighbours[a as usize].push(b);
                }
                if !neighbours[b as usize].contains(&a) {
                    neighbours[b as usize].push(a);
                }
            }
        };
        check(g.idx((x + 1) % g.width, y));
        if y + 1 < g.height {
            check(i + g.width);
        }
    }
    // Biggest first; each takes its own colour if no coloured neighbour has it, else the next free one.
    let mut order: Vec<usize> = (0..np).filter(|&p| area[p] > 0).collect();
    order.sort_by_key(|&p| (Reverse(area[p]), p));
    let mut chosen: Vec<Option<usize>> = vec![None; np];
    for p in order {
        let start = PALETTE.iter().position(|c| *c == wanted[p]).unwrap_or(p % PALETTE.len());
        let taken: Vec<usize> = neighbours[p].iter().filter_map(|&q| chosen[q as usize]).collect();
        let pick = (0..PALETTE.len()).map(|k| (start + k) % PALETTE.len()).find(|k| !taken.contains(k)).unwrap_or(start);
        chosen[p] = Some(pick);
    }
    (0..np).map(|p| chosen[p].map_or(wanted[p], |k| PALETTE[k])).collect()
}

/// A label curve through each polity's territory, like those for seas and continents.
fn label_curves(g: &Grid, owner: &[u32], np: usize) -> Vec<Option<LabelPath>> {
    // Distance from each owned cell to the edge of its polity's land (breadth-first from the edges).
    let n = g.len();
    let mut dist = vec![u32::MAX; n];
    let mut q = VecDeque::new();
    for i in 0..n {
        if owner[i] == NONE {
            continue;
        }
        let mut edge = false;
        g.for_n4(i, |j| edge |= owner[j] != owner[i]);
        if edge {
            dist[i] = 0;
            q.push_back(i);
        }
    }
    while let Some(c) = q.pop_front() {
        let d = dist[c] + 1;
        g.for_n4(c, |m| {
            if owner[m] == owner[c] && dist[m] == u32::MAX {
                dist[m] = d;
                q.push_back(m);
            }
        });
    }
    // The anchor of each polity is its cell farthest from the edge.
    let mut anchor: Vec<(u32, usize)> = vec![(0, usize::MAX); np];
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); np];
    for i in 0..n {
        let o = owner[i];
        if o == NONE {
            continue;
        }
        cells[o as usize].push(i as u32);
        let d = if dist[i] == u32::MAX { 0 } else { dist[i] };
        if d > anchor[o as usize].0 || anchor[o as usize].1 == usize::MAX {
            anchor[o as usize] = (d, i);
        }
    }
    (0..np)
        .map(|p| {
            let (_, a) = anchor[p];
            if a == usize::MAX || cells[p].len() < 12 {
                return None;
            }
            let (ax, ay) = g.xy(a);
            let anchor = [ax as f32 + 0.5, ay as f32 + 0.5];
            // Cells near the anchor, with x unwrapped around it.
            let pts: Vec<[f32; 2]> = cells[p]
                .iter()
                .filter_map(|&i| {
                    let (x, y) = g.xy(i as usize);
                    let dx = g.dx(anchor[0], x as f32 + 0.5);
                    (dx.abs() <= g.width as f32 / 4.0).then_some([anchor[0] + dx, y as f32 + 0.5])
                })
                .collect();
            worldgen::labels::fit(&pts, anchor)
        })
        .collect()
}
