//! Geology: what the land is made of.
//!
//! Every world gets its own catalogue of minerals, and none of them has a
//! real-world name. Each is just a bundle of physical [`Props`]: how hard it
//! is, whether it breaks to a keen edge, whether heat and fuel free a metal
//! from it, whether it melts to clear glass, and so on. The civilisation
//! simulation reads only those numbers, so the technology a culture can build
//! follows from the stones it actually finds. One world's glassy volcanic rock
//! may be brittle and dull, another's superb. One world's only metal may melt
//! at 300 °C, another's need a furnace no early people can build.
//!
//! Each land cell has a **bedrock** (a common rock, from its geological
//! setting) and possibly a **deposit**: a rarer material such as clay, an
//! ore, a fuel, salt or a glassy stone. Settings come from plate tectonics
//! (volcanic arcs, mountain belts, old shields), relief, climate and rivers.

use crate::noise::Fbm;
use crate::rng::Rng;
use crate::World;
// Rust: rayon's prelude adds parallel iterators (.into_par_iter()) to ranges and Vecs.
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// "No mineral here" (water cells, and cells without a deposit).
pub const NO_MINERAL: u8 = u8::MAX;

/// Physical properties of a material: a mineral here, or (in the civ crate)
/// a plant or an animal. Unless noted, each is 0 (none) to 1 (extreme).
// Rust: deriving Default gives Props::default() with every field 0.0, so callers can write `Props { hardness: 0.5, ..Default::default() }` and list only the fields they care about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Props {
    /// Resists scratching and wear.
    pub hardness: f32,
    /// Resists shattering when struck.
    pub toughness: f32,
    /// How keen an edge it breaks or grinds to.
    pub sharpness: f32,
    /// Bends and can be hammered into shape without cracking.
    pub malleability: f32,
    /// Temperature (°C) at which it melts (for an ore: the freed metal's).
    pub melting: f32,
    /// How much metal heat and fuel can free from it (1 = already pure metal).
    pub reducible: f32,
    /// Shapeable when wet, hardening when fired (clays).
    pub plasticity: f32,
    /// Burns hot and long.
    pub fuel: f32,
    /// Burnt and wetted, sets into a hard paste (lime-like rocks).
    pub binder: f32,
    /// Keeps food from spoiling (salt-like).
    pub preservative: f32,
    /// Clear, or melts to clear glass.
    pub transparency: f32,
    /// Carries heat and current (metals).
    pub conductivity: f32,
    /// Grams per cubic centimetre; below 1 it floats.
    pub density: f32,
    /// Long, strong strands (plant fibres, hair, sinew, some minerals).
    pub fibre: f32,
    /// Springs back when bent.
    pub flexibility: f32,
    /// Keeps warmth in (fur, down, felt).
    pub insulation: f32,
    /// Food value (living things).
    pub nutrition: f32,
    /// How readily a living thing can be domesticated.
    pub tame: f32,
    /// Pulling and carrying power (animals).
    pub strength: f32,
    /// Bioactive: medicine or poison.
    pub potency: f32,
    /// Gives a strong, lasting colour.
    pub pigment: f32,
    /// Beauty and shine; how much it is prized.
    pub lustre: f32,
    /// How easily hand tools carve and shape it.
    pub workability: f32,
}

/// Where a mineral forms. Used to place deposits and in descriptions, never
/// by the technology simulation (which sees only properties).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Setting {
    /// Old, worn-down crystalline interiors of continents.
    Shield,
    /// Mountain belts where plates collide.
    Mountains,
    /// Volcanic arcs, rifts and hotspots.
    Volcanic,
    /// Lowland sedimentary basins.
    Basin,
    /// River floodplains and lake shores.
    Floodplain,
    /// Sea coasts.
    Coast,
    /// Dry lands.
    Desert,
    /// Wet lowlands: marshes and fens.
    Wetland,
}

impl Setting {
    pub const ALL: [Setting; 8] = [
        Setting::Shield,
        Setting::Mountains,
        Setting::Volcanic,
        Setting::Basin,
        Setting::Floodplain,
        Setting::Coast,
        Setting::Desert,
        Setting::Wetland,
    ];

    /// Words for descriptions ("found in mountain belts").
    pub fn phrase(self) -> &'static str {
        match self {
            Setting::Shield => "old worn uplands",
            Setting::Mountains => "mountain belts",
            Setting::Volcanic => "volcanic country",
            Setting::Basin => "lowland basins",
            Setting::Floodplain => "river plains and lake shores",
            Setting::Coast => "sea coasts",
            Setting::Desert => "dry lands",
            Setting::Wetland => "marshes and fens",
        }
    }
}

/// One mineral of this world's catalogue.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mineral {
    pub props: Props,
    pub color: [u8; 3],
    /// Where it forms.
    pub setting: Setting,
    /// A common rock that makes up whole landscapes (false: a scattered deposit).
    pub bedrock: bool,
    /// For deposits: how hard they are to come across (0 common, 1 very rare).
    pub rarity: f32,
}

/// What the land is made of, cell by cell.
// Rust: derive(Default) makes an empty Geology; World uses it for saves from before geology existed.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Geology {
    pub minerals: Vec<Mineral>,
    /// Index into `minerals` for every cell (NO_MINERAL over water).
    pub bedrock: Vec<u8>,
    /// A special deposit in the cell, if any (NO_MINERAL if none).
    pub deposit: Vec<u8>,
    /// The geological setting of each land cell (as `Setting as u8`; NO_MINERAL over water).
    pub setting: Vec<u8>,
}

impl Geology {
    /// Whether this geology was computed for a grid of `n` cells.
    pub fn is_ready(&self, n: usize) -> bool {
        self.bedrock.len() == n && !self.minerals.is_empty()
    }

    /// The setting of a land cell, if it has one.
    pub fn setting_at(&self, i: usize) -> Option<Setting> {
        // Rust: `.get(i)` avoids a panic on a bad index; `.copied()` turns Option<&u8> into Option<u8>.
        let s = self.setting.get(i).copied()?;
        Setting::ALL.get(s as usize).copied()
    }
}

// --- The catalogue ---

// A random number in [lo, hi).
// Rust: a small free function taking the RNG by mutable reference, so each call advances the caller's stream.
fn r(rng: &mut Rng, lo: f32, hi: f32) -> f32 {
    rng.range(lo as f64, hi as f64) as f32
}

// A colour near `base`, varied by up to `spread` per channel.
fn tint(rng: &mut Rng, base: [u8; 3], spread: f32) -> [u8; 3] {
    // Rust: arrays have .map(); the closure runs once per channel and builds a new array.
    base.map(|c| (c as f32 + r(rng, -spread, spread)).clamp(0.0, 255.0) as u8)
}

/// This world's minerals. Depends only on the seed, so the catalogue (and
/// every mineral's index) stays the same when terrain is sculpted.
pub fn catalogue(seed: u64) -> Vec<Mineral> {
    let mut rng = Rng::derive(seed, 0x6E0_1061);
    let mut out: Vec<Mineral> = Vec::new();
    // Rust: a closure that takes `out` as a parameter instead of capturing it, so `rng` can still be borrowed separately by each call's arguments.
    let push = |out: &mut Vec<Mineral>, props: Props, color: [u8; 3], setting: Setting, bedrock: bool, rarity: f32| {
        out.push(Mineral { props, color, setting, bedrock, rarity });
    };

    // Bedrock 0–1: hard crystalline rocks of shields and mountains.
    for setting in [Setting::Shield, Setting::Mountains] {
        let p = Props {
            hardness: r(&mut rng, 0.55, 0.8),
            toughness: r(&mut rng, 0.45, 0.75),
            sharpness: r(&mut rng, 0.05, 0.3),
            melting: r(&mut rng, 1150.0, 1350.0),
            density: r(&mut rng, 2.6, 3.0),
            workability: r(&mut rng, 0.1, 0.3),
            lustre: r(&mut rng, 0.05, 0.35),
            ..Default::default()
        };
        let base = [[150, 140, 132], [176, 160, 150], [110, 112, 118]][rng.below(3)];
        let c = tint(&mut rng, base, 25.0);
        push(&mut out, p, c, setting, true, 0.0);
    }
    // Bedrock 2: dark volcanic rock.
    let p = Props {
        hardness: r(&mut rng, 0.5, 0.7),
        toughness: r(&mut rng, 0.55, 0.8),
        sharpness: r(&mut rng, 0.05, 0.35),
        melting: r(&mut rng, 1050.0, 1250.0),
        density: r(&mut rng, 2.8, 3.1),
        workability: r(&mut rng, 0.1, 0.3),
        ..Default::default()
    };
    let c = tint(&mut rng, [60, 58, 62], 18.0);
    push(&mut out, p, c, Setting::Volcanic, true, 0.0);
    // Bedrock 3–4: soft layered rocks of basins and lowlands. Some burn to a binder.
    for setting in [Setting::Basin, Setting::Floodplain] {
        let binder = if rng.f64() < 0.55 { r(&mut rng, 0.4, 0.9) } else { r(&mut rng, 0.0, 0.15) };
        let p = Props {
            hardness: r(&mut rng, 0.2, 0.45),
            toughness: r(&mut rng, 0.2, 0.5),
            sharpness: r(&mut rng, 0.0, 0.15),
            melting: r(&mut rng, 900.0, 1300.0),
            density: r(&mut rng, 2.1, 2.6),
            workability: r(&mut rng, 0.45, 0.8),
            binder,
            ..Default::default()
        };
        let base = [[214, 200, 170], [190, 160, 120], [168, 150, 130]][rng.below(3)];
        let c = tint(&mut rng, base, 22.0);
        push(&mut out, p, c, setting, true, 0.0);
    }

    // Deposits. Rarity sets how often they turn up (see `place_deposits`).
    // Glassy stones that break to keen edges: one volcanic, one as nodules in soft rock.
    for (setting, chance) in [(Setting::Volcanic, 0.9), (Setting::Basin, 0.8), (Setting::Shield, 0.35)] {
        if rng.f64() < chance {
            let p = Props {
                hardness: r(&mut rng, 0.5, 0.75),
                toughness: r(&mut rng, 0.05, 0.35),
                sharpness: r(&mut rng, 0.55, 0.97),
                melting: r(&mut rng, 900.0, 1600.0),
                density: r(&mut rng, 2.3, 2.7),
                transparency: r(&mut rng, 0.0, 0.5),
                workability: r(&mut rng, 0.2, 0.4),
                lustre: r(&mut rng, 0.2, 0.6),
                ..Default::default()
            };
            let base = [[30, 30, 36], [120, 96, 70], [60, 92, 70], [170, 160, 150]][rng.below(4)];
            let c = tint(&mut rng, base, 20.0);
            push(&mut out, p, c, setting, false, r(&mut rng, 0.25, 0.5));
        }
    }
    // Clays: river and marsh muds that can be shaped and fired.
    for setting in [Setting::Floodplain, Setting::Wetland] {
        let p = Props {
            plasticity: r(&mut rng, 0.55, 0.97),
            hardness: r(&mut rng, 0.05, 0.2),
            melting: r(&mut rng, 950.0, 1450.0),
            density: r(&mut rng, 1.7, 2.3),
            workability: r(&mut rng, 0.8, 1.0),
            pigment: r(&mut rng, 0.0, 0.4),
            ..Default::default()
        };
        let base = [[176, 98, 64], [150, 140, 128], [214, 196, 168]][rng.below(3)];
        let c = tint(&mut rng, base, 20.0);
        push(&mut out, p, c, setting, false, r(&mut rng, 0.05, 0.3));
    }
    // Ores: rocks that hold a metal. Their metals differ wildly from world to world.
    let n_ores = 3 + rng.below(4);
    for k in 0..n_ores {
        let setting = [Setting::Mountains, Setting::Volcanic, Setting::Basin, Setting::Shield, Setting::Mountains][rng.below(5)];
        // The first ore of every world melts low enough for early furnaces; the rest anywhere.
        let melting = if k == 0 { r(&mut rng, 230.0, 1150.0) } else { r(&mut rng, 250.0, 1700.0) };
        let p = Props {
            reducible: r(&mut rng, 0.3, 0.9),
            melting,
            hardness: r(&mut rng, 0.15, 0.85),
            toughness: r(&mut rng, 0.4, 0.95),
            malleability: r(&mut rng, 0.3, 0.95),
            conductivity: r(&mut rng, 0.4, 1.0),
            density: r(&mut rng, 4.5, 19.0),
            lustre: r(&mut rng, 0.2, 0.9),
            workability: r(&mut rng, 0.1, 0.3),
            ..Default::default()
        };
        let base = [[150, 80, 60], [90, 110, 90], [60, 60, 70], [170, 150, 110], [120, 90, 120]][rng.below(5)];
        let c = tint(&mut rng, base, 25.0);
        push(&mut out, p, c, setting, false, r(&mut rng, 0.4, 0.75));
    }
    // A metal found pure (in river gravels or veins), soft and shining.
    if rng.f64() < 0.75 {
        let setting = if rng.f64() < 0.6 { Setting::Floodplain } else { Setting::Mountains };
        let p = Props {
            reducible: 1.0,
            melting: r(&mut rng, 600.0, 1300.0),
            hardness: r(&mut rng, 0.1, 0.35),
            toughness: r(&mut rng, 0.6, 0.95),
            malleability: r(&mut rng, 0.8, 1.0),
            conductivity: r(&mut rng, 0.6, 1.0),
            density: r(&mut rng, 8.0, 20.0),
            lustre: r(&mut rng, 0.75, 1.0),
            workability: r(&mut rng, 0.4, 0.7),
            ..Default::default()
        };
        let base = [[230, 190, 80], [210, 210, 220], [210, 140, 100]][rng.below(3)];
        let c = tint(&mut rng, base, 15.0);
        push(&mut out, p, c, setting, false, r(&mut rng, 0.65, 0.85));
    }
    // Fuels: black seams in wet basins, and dark seeps in dry ones.
    for (setting, chance) in [(Setting::Wetland, 0.85), (Setting::Basin, 0.6), (Setting::Desert, 0.4)] {
        if rng.f64() < chance {
            let p = Props {
                fuel: r(&mut rng, 0.6, 1.0),
                hardness: r(&mut rng, 0.05, 0.3),
                density: r(&mut rng, 0.8, 1.6),
                workability: r(&mut rng, 0.4, 0.8),
                pigment: r(&mut rng, 0.1, 0.5),
                ..Default::default()
            };
            let c = tint(&mut rng, [34, 30, 28], 12.0);
            push(&mut out, p, c, setting, false, r(&mut rng, 0.3, 0.6));
        }
    }
    // Salts of dry basins and hot coasts.
    for (setting, chance) in [(Setting::Desert, 0.9), (Setting::Coast, 0.6)] {
        if rng.f64() < chance {
            let p = Props {
                preservative: r(&mut rng, 0.6, 1.0),
                hardness: r(&mut rng, 0.1, 0.3),
                density: r(&mut rng, 2.0, 2.4),
                transparency: r(&mut rng, 0.1, 0.6),
                workability: r(&mut rng, 0.5, 0.9),
                ..Default::default()
            };
            let c = tint(&mut rng, [235, 230, 222], 15.0);
            push(&mut out, p, c, setting, false, r(&mut rng, 0.2, 0.5));
        }
    }
    // Sands that may melt to glass.
    let setting = if rng.f64() < 0.5 { Setting::Coast } else { Setting::Desert };
    let p = Props {
        transparency: r(&mut rng, 0.3, 0.95),
        melting: r(&mut rng, 1000.0, 1750.0),
        hardness: r(&mut rng, 0.5, 0.7),
        density: r(&mut rng, 1.5, 2.0),
        workability: r(&mut rng, 0.6, 0.9),
        ..Default::default()
    };
    let c = tint(&mut rng, [226, 210, 170], 20.0);
    push(&mut out, p, c, setting, false, r(&mut rng, 0.1, 0.3));
    // Earths and crusts that give strong colours.
    for setting in [Setting::Desert, Setting::Volcanic, Setting::Basin] {
        if rng.f64() < 0.7 {
            let p = Props {
                pigment: r(&mut rng, 0.6, 1.0),
                hardness: r(&mut rng, 0.1, 0.4),
                density: r(&mut rng, 2.0, 4.0),
                workability: r(&mut rng, 0.6, 0.9),
                potency: r(&mut rng, 0.0, 0.5),
                ..Default::default()
            };
            let base = [[180, 60, 40], [200, 160, 40], [70, 120, 160], [150, 60, 130], [80, 140, 70]][rng.below(5)];
            let c = tint(&mut rng, base, 25.0);
            push(&mut out, p, c, setting, false, r(&mut rng, 0.3, 0.6));
        }
    }
    // Gemstones: hard, clear and prized.
    for _ in 0..1 + rng.below(2) {
        let setting = if rng.f64() < 0.6 { Setting::Mountains } else { Setting::Shield };
        let p = Props {
            hardness: r(&mut rng, 0.75, 1.0),
            toughness: r(&mut rng, 0.3, 0.7),
            sharpness: r(&mut rng, 0.3, 0.8),
            transparency: r(&mut rng, 0.5, 1.0),
            melting: r(&mut rng, 1600.0, 2100.0),
            density: r(&mut rng, 2.6, 4.2),
            lustre: r(&mut rng, 0.8, 1.0),
            ..Default::default()
        };
        let base = [[200, 40, 60], [40, 90, 200], [40, 170, 90], [230, 230, 240], [150, 60, 200]][rng.below(5)];
        let c = tint(&mut rng, base, 20.0);
        push(&mut out, p, c, setting, false, r(&mut rng, 0.8, 0.92));
    }
    // A frothy volcanic stone light enough to float.
    if rng.f64() < 0.6 {
        let p = Props {
            density: r(&mut rng, 0.4, 0.95),
            hardness: r(&mut rng, 0.25, 0.45),
            toughness: r(&mut rng, 0.1, 0.3),
            workability: r(&mut rng, 0.5, 0.8),
            ..Default::default()
        };
        let c = tint(&mut rng, [196, 190, 180], 20.0);
        push(&mut out, p, c, Setting::Volcanic, false, r(&mut rng, 0.3, 0.6));
    }
    // A stringy rock that doesn't burn.
    if rng.f64() < 0.3 {
        let p = Props {
            fibre: r(&mut rng, 0.5, 0.8),
            melting: r(&mut rng, 1400.0, 1700.0),
            hardness: r(&mut rng, 0.2, 0.4),
            toughness: r(&mut rng, 0.3, 0.6),
            density: r(&mut rng, 2.4, 2.8),
            workability: r(&mut rng, 0.4, 0.6),
            ..Default::default()
        };
        let c = tint(&mut rng, [190, 200, 180], 15.0);
        push(&mut out, p, c, Setting::Mountains, false, r(&mut rng, 0.6, 0.8));
    }
    out
}

// --- Settings ---

/// The geological setting of every cell (None over water).
fn settings(world: &World) -> Vec<Option<Setting>> {
    let g = world.grid;
    let n = g.len();
    let (near, kind) = boundaries(world);
    // A low-frequency field that splits continental interiors into shields and basins.
    let interior = Fbm::new(world.params.seed ^ 0x5E_11D0, 3, 2.5);
    // Rust: into_par_iter() on a range splits the cells across CPU cores; each closure call is independent.
    (0..n)
        .into_par_iter()
        .map(|i| {
            if world.is_water(i) {
                return None;
            }
            let e = world.elevation[i];
            // Relief: the biggest height step to a neighbour.
            let mut relief = 0.0f32;
            let mut coast = false;
            let mut lake_shore = false;
            g.for_n4(i, |j| {
                relief = relief.max((world.elevation[j].max(0.0) - e).abs());
                if world.elevation[j] <= 0.0 && !world.lake[j] {
                    coast = true;
                }
                if world.lake[j] {
                    lake_shore = true;
                }
            });
            // Rust: `Some(x)` wraps a value in an Option; every branch below returns one.
            if near[i] && kind[i] == Setting::Volcanic {
                return Some(Setting::Volcanic);
            }
            if (near[i] && kind[i] == Setting::Mountains) || e > 1900.0 || relief > 700.0 {
                return Some(Setting::Mountains);
            }
            let m = world.moisture[i];
            if m < 0.18 {
                return Some(Setting::Desert);
            }
            if (world.flow[i] >= world.river_threshold * 3.0 || lake_shore) && e < 700.0 {
                return Some(Setting::Floodplain);
            }
            if coast {
                return Some(Setting::Coast);
            }
            if m > 0.72 && e < 450.0 {
                return Some(Setting::Wetland);
            }
            let p = g.unit(i);
            if interior.get(p) > 0.12 || e > 900.0 { Some(Setting::Shield) } else { Some(Setting::Basin) }
        })
        .collect()
}

/// Which cells are near a plate boundary, and whether that boundary builds
/// volcanoes (subduction, rifts) or mountain belts (continents colliding).
fn boundaries(world: &World) -> (Vec<bool>, Vec<Setting>) {
    let g = world.grid;
    let n = g.len();
    let mut kind = vec![Setting::Basin; n];
    let mut dist = vec![u32::MAX; n];
    let mut q = VecDeque::new();
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    for i in 0..n {
        let pi = world.plate_of[i] as usize;
        let mut best: Option<Setting> = None;
        g.for_n4(i, |j| {
            let pj = world.plate_of[j] as usize;
            if pj == pi {
                return;
            }
            let (a, b) = (&world.plates[pi], &world.plates[pj]);
            let dir = sub(b.center, a.center);
            let len = dot(dir, dir).sqrt().max(1e-9);
            // How fast the plates close on each other (> 0) or pull apart (< 0).
            let conv = dot(sub(a.velocity, b.velocity), dir) / len;
            let k = if conv > 0.15 && a.continental && b.continental {
                Setting::Mountains
            } else if conv > 0.15 || conv < -0.35 {
                // Subduction makes arcs of volcanoes; fast rifting makes them too.
                Setting::Volcanic
            } else {
                return;
            };
            // Rust: `best.get_or_insert(k)` would keep the first; here volcanic wins over mountains.
            if best != Some(Setting::Volcanic) {
                best = Some(k);
            }
        });
        if let Some(k) = best {
            kind[i] = k;
            dist[i] = 0;
            q.push_back(i);
        }
    }
    // Spread each boundary's kind a short way into both plates (a breadth-first flood).
    let reach = (g.width as u32 / 70).max(3);
    while let Some(c) = q.pop_front() {
        let d = dist[c] + 1;
        if d > reach {
            continue;
        }
        let k = kind[c];
        g.for_n4(c, |m| {
            if dist[m] == u32::MAX {
                dist[m] = d;
                kind[m] = k;
                q.push_back(m);
            }
        });
    }
    // Rust: `.iter().map(|&d| ...)` reads each u32 by value; the result is a new Vec<bool>.
    (dist.iter().map(|&d| d != u32::MAX).collect(), kind)
}

// --- Putting it together ---

/// Computes the geology of a world from its terrain, climate and rivers.
pub fn compute(world: &World) -> Geology {
    let minerals = catalogue(world.params.seed);
    let sett = settings(world);
    // Which bedrock each setting gets (the catalogue's first five entries, see above).
    let bedrock_for = |s: Setting, i: usize| -> u8 {
        match s {
            Setting::Shield => 0,
            Setting::Mountains => 1,
            Setting::Volcanic => 2,
            Setting::Basin | Setting::Wetland | Setting::Desert => 3,
            // Coasts and floodplains: the soft floodplain rock, or the basin rock in places.
            Setting::Floodplain | Setting::Coast => {
                if (i * 2_654_435_761) % 7 < 3 { 3 } else { 4 }
            }
        }
    };
    let bedrock: Vec<u8> = sett.iter().enumerate().map(|(i, s)| s.map_or(NO_MINERAL, |s| bedrock_for(s, i))).collect();
    let deposit = place_deposits(world, &minerals, &sett);
    let setting = sett.iter().map(|s| s.map_or(NO_MINERAL, |s| s as u8)).collect();
    Geology { minerals, bedrock, deposit, setting }
}

/// Scatters deposits in clusters: each mineral has its own noise field, and
/// a cell of the right setting gets the mineral where that field is high
/// enough (rarer minerals need higher values). Where several qualify, the
/// strongest wins.
///
/// Ores, glassy stones, fuels and gems also belong to **provinces**: each
/// tectonic plate either has a given one or doesn't, the way real ore belts
/// follow particular stretches of crust. So one continent may have a metal
/// another continent lacks entirely.
fn place_deposits(world: &World, minerals: &[Mineral], sett: &[Option<Setting>]) -> Vec<u8> {
    let g = &world.grid;
    let seed = world.params.seed;
    // For each mineral and plate: does this plate's crust hold it? (Clays, salts, sands and earths are everywhere.)
    let n_plates = world.plates.len();
    let mut rng = Rng::derive(seed, 0x9E0_9A0);
    let provincial = |m: &Mineral| m.props.reducible > 0.0 || m.props.sharpness > 0.5 || m.props.fuel > 0.5 || m.props.lustre > 0.75;
    // Rust: a Vec of Vec<bool>, mineral by plate; computed in a fixed order so it's the same every time.
    let held: Vec<Vec<bool>> = minerals
        .iter()
        .map(|m| (0..n_plates).map(|_| !provincial(m) || rng.f64() < 0.55).collect())
        .collect();
    // One noise field per mineral; districts about a twentieth of the map across.
    let fields: Vec<Fbm> = (0..minerals.len()).map(|k| Fbm::new(seed ^ (0xDE90 + k as u64 * 7919), 3, 9.0)).collect();
    // For each setting, the deposits that form there (index, threshold).
    // Rust: an array of Vecs indexed by `Setting as usize`; std::array::from_fn builds it by calling the closure for each index.
    let by_setting: [Vec<(usize, f64)>; 8] = std::array::from_fn(|s| {
        minerals
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.bedrock && m.setting as usize == s)
            .map(|(k, m)| (k, 0.12 + 0.5 * m.rarity as f64))
            .collect()
    });
    (0..g.len())
        .into_par_iter()
        .map(|i| {
            let Some(s) = sett[i] else { return NO_MINERAL };
            let p = g.unit(i);
            let plate = world.plate_of[i] as usize;
            let mut best = (0.0f64, NO_MINERAL);
            for &(k, thr) in &by_setting[s as usize] {
                if !held[k].get(plate).copied().unwrap_or(true) {
                    continue;
                }
                let v = fields[k].get(p) - thr;
                if v > best.0 {
                    best = (v, k as u8);
                }
            }
            best.1
        })
        .collect()
}
