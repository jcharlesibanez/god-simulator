//! Whittaker-style biome classification.

use serde::{Deserialize, Serialize};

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

    pub fn is_water(self) -> bool {
        matches!(self, Biome::Ocean | Biome::SeaIce | Biome::Lake)
    }
}

/// `t` in °C, `m` in [0, 1], `e` in metres.
pub fn classify(t: f32, m: f32, e: f32, lake: bool) -> Biome {
    if lake {
        return Biome::Lake;
    }
    if e <= 0.0 {
        return if t < -9.0 { Biome::SeaIce } else { Biome::Ocean };
    }
    if t < -12.0 {
        return Biome::IceCap;
    }
    if e > 3200.0 || (e > 2200.0 && t < 2.0) {
        return Biome::Alpine;
    }
    if t < -1.0 {
        return Biome::Tundra;
    }
    if t < 6.0 {
        return if m < 0.22 { Biome::Tundra } else { Biome::Taiga };
    }
    if t < 19.0 {
        return match m {
            m if m < 0.14 => Biome::Desert,
            m if m < 0.32 => Biome::TemperateGrassland,
            m if m < 0.45 => Biome::Shrubland,
            m if m < 0.78 => Biome::TemperateForest,
            _ => Biome::TemperateRainforest,
        };
    }
    match m {
        m if m < 0.18 => Biome::Desert,
        m if m < 0.42 => Biome::Savanna,
        m if m < 0.68 => Biome::TropicalSeasonalForest,
        _ => Biome::TropicalRainforest,
    }
}
