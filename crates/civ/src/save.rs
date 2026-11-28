//! Save files holding a world, its life and its civilisations.
//!
//! Same container as before (`GSW` magic, a format version byte, then
//! zstd-compressed MessagePack). Version 3 adds civilisation. Older files
//! still load: version 1 (world only) and version 2 (world + life) come back
//! with no civilisation, and the game begins one if the people are alive.

use crate::Civ;
use life::Biosphere;
use serde::{Deserialize, Serialize};
use std::path::Path;
use worldgen::World;
// Rust: `pub use` re-exports the error type, so the game can name it as civ::save::SaveError.
pub use worldgen::save::SaveError;

const MAGIC: &[u8; 3] = b"GSW";
/// Version 3: a [`Planet`] with civilisation.
const VERSION: u8 = 3;

/// Everything a save file holds.
#[derive(Serialize, Deserialize)]
pub struct Planet {
    pub world: World,
    pub life: Option<Biosphere>,
    pub civ: Option<Civ>,
}

// Borrows the parts, so saving copies nothing.
// Rust: the lifetime 'a ties the borrowed fields to whatever they point at.
#[derive(Serialize)]
struct PlanetRef<'a> {
    world: &'a World,
    life: Option<&'a Biosphere>,
    civ: Option<&'a Civ>,
}

pub fn to_bytes(world: &World, life: Option<&Biosphere>, civ: Option<&Civ>) -> Result<Vec<u8>, SaveError> {
    let packed = rmp_serde::to_vec_named(&PlanetRef { world, life, civ }).map_err(|e| SaveError::Encode(e.to_string()))?;
    let compressed = zstd::encode_all(&packed[..], 3)?;
    let mut out = Vec::with_capacity(compressed.len() + 4);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&compressed);
    Ok(out)
}

pub fn from_bytes(bytes: &[u8]) -> Result<Planet, SaveError> {
    if bytes.len() < 4 || &bytes[..3] != MAGIC {
        return Err(SaveError::NotASave);
    }
    match bytes[3] {
        // Older saves: let the life crate read them.
        1 | 2 => {
            let p = life::save::from_bytes(bytes)?;
            Ok(Planet { world: p.world, life: p.life, civ: None })
        }
        VERSION => {
            let packed = zstd::decode_all(&bytes[4..]).map_err(|e| SaveError::Decode(e.to_string()))?;
            let planet: Planet = rmp_serde::from_slice(&packed).map_err(|e| SaveError::Decode(e.to_string()))?;
            let n = planet.world.grid.len();
            if planet.world.elevation.len() != n || planet.world.feature_of.len() != n {
                return Err(SaveError::Decode("grid size mismatch".into()));
            }
            if let Some(b) = &planet.life {
                let ok = b.plants.len() == life::env::COUNT && b.species.iter().all(|s| !s.is_alive() || s.pop.len() == life::env::COUNT);
                if !ok {
                    return Err(SaveError::Decode("life data size mismatch".into()));
                }
            }
            if let Some(c) = &planet.civ {
                let k = life::env::COUNT;
                let ok = c.pop.len() == k && c.culture_of.len() == k && c.owner.len() == k && c.settlement_of.len() == k && c.drift.len() == k;
                if !ok || planet.life.is_none() {
                    return Err(SaveError::Decode("civilisation data size mismatch".into()));
                }
            }
            Ok(planet)
        }
        v => Err(SaveError::UnsupportedVersion(v)),
    }
}

/// Writes atomically (temp file + rename) so a crash never corrupts a save.
pub fn save_file(path: &Path, world: &World, life: Option<&Biosphere>, civ: Option<&Civ>) -> Result<(), SaveError> {
    let bytes = to_bytes(world, life, civ)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("gsw.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Loads a save. Life and civilisation still have to be prepared for the
/// world (`Biosphere::refresh_env`, then `Civ::prepare`) before they tick.
pub fn load_file(path: &Path) -> Result<Planet, SaveError> {
    from_bytes(&std::fs::read(path)?)
}
