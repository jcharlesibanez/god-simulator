//! Whittaker-style biome classification.

use serde::{Deserialize, Serialize};

// Rust: Hash lets Biome be used as a HashMap/HashSet key. A field-less enum is just a small integer underneath, so Copy is cheap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Biome {
    Ocean,
    SeaIce,
    Lake,
    IceCap,
    Tundra,
    Taiga,
    TemperateGrassland,
    Shrubland,
    TemperateForest,
    TemperateRainforest,
    Desert,
    Savanna,
    TropicalSeasonalForest,
    TropicalRainforest,
    Alpine,
}

impl Biome {
    // Every biome, for legends and iteration.
    pub const ALL: [Biome; 15] = [
        Biome::Ocean,
        Biome::SeaIce,
        Biome::Lake,
        Biome::IceCap,
        Biome::Tundra,
        Biome::Taiga,
        Biome::TemperateGrassland,
        Biome::Shrubland,
        Biome::TemperateForest,
        Biome::TemperateRainforest,
        Biome::Desert,
        Biome::Savanna,
        Biome::TropicalSeasonalForest,
        Biome::TropicalRainforest,
        Biome::Alpine,
    ];

    // Display name.
    pub fn name(self) -> &'static str {
        match self {
            Biome::Ocean => "Ocean",
            Biome::SeaIce => "Sea ice",
            Biome::Lake => "Lake",
            Biome::IceCap => "Ice cap",
            Biome::Tundra => "Tundra",
            Biome::Taiga => "Boreal forest",
            Biome::TemperateGrassland => "Temperate grassland",
            Biome::Shrubland => "Shrubland",
            Biome::TemperateForest => "Temperate forest",
            Biome::TemperateRainforest => "Temperate rainforest",
            Biome::Desert => "Desert",
            Biome::Savanna => "Savanna",
            Biome::TropicalSeasonalForest => "Tropical seasonal forest",
            Biome::TropicalRainforest => "Tropical rainforest",
            Biome::Alpine => "Alpine",
        }
    }

    // Rust: matches!(value, pattern) is a macro returning true if the value fits the pattern; `|` means "or".
    pub fn is_water(self) -> bool {
        matches!(self, Biome::Ocean | Biome::SeaIce | Biome::Lake)
    }
}

/// `t` in °C, `m` in [0, 1], `e` in metres.
pub fn classify(t: f32, m: f32, e: f32, lake: bool) -> Biome {
    // Lakes override everything else.
    if lake {
        // Rust: `return` exits early; the final match at the bottom is returned implicitly.
        return Biome::Lake;
    }
    // Sea cells: frozen over if cold enough.
    if e <= 0.0 {
        return if t < -9.0 { Biome::SeaIce } else { Biome::Ocean };
    }
    // Permanently frozen land.
    if t < -12.0 {
        return Biome::IceCap;
    }
    // High mountains (or cold, fairly high ones) are alpine regardless of rainfall.
    if e > 3200.0 || (e > 2200.0 && t < 2.0) {
        return Biome::Alpine;
    }
    // Cold: tundra.
    if t < -1.0 {
        return Biome::Tundra;
    }
    // Cool: boreal forest where wet enough, tundra where dry.
    if t < 6.0 {
        return if m < 0.22 { Biome::Tundra } else { Biome::Taiga };
    }
    // Temperate: moisture bands from desert to rainforest.
    if t < 19.0 {
        return match m {
            // Rust: `m if cond =>` is a match guard: the arm applies only when the condition holds. `_` catches everything else.
            m if m < 0.14 => Biome::Desert,
            m if m < 0.32 => Biome::TemperateGrassland,
            m if m < 0.45 => Biome::Shrubland,
            m if m < 0.78 => Biome::TemperateForest,
            _ => Biome::TemperateRainforest,
        };
    }
    // Tropical (19 °C and up): moisture bands from desert to rainforest.
    match m {
        m if m < 0.18 => Biome::Desert,
        m if m < 0.42 => Biome::Savanna,
        m if m < 0.68 => Biome::TropicalSeasonalForest,
        _ => Biome::TropicalRainforest,
    }
}
