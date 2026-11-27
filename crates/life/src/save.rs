//! Save files holding a world and its life.
//!
//! Same container as `worldgen::save` (`GSW` magic, a format version byte,
//! then zstd-compressed MessagePack). Version 1 files (Milestone 1, world
//! only) still load, just without life; the game then generates some.

use crate::Biosphere;
use serde::{Deserialize, Serialize};
use std::path::Path;
use worldgen::World;
// Rust: `pub use` re-exports worldgen's error type, so callers can write life::save::SaveError.
pub use worldgen::save::SaveError;

const MAGIC: &[u8; 3] = b"GSW";
/// Version 2: a [`Planet`] (world + biosphere).
const VERSION: u8 = 2;

/// Everything a save file holds.
// Rust: Serialize/Deserialize derive works because World and Option<Biosphere> are themselves serialisable.
#[derive(Serialize, Deserialize)]
pub struct Planet {
    pub world: World,
    pub life: Option<Biosphere>,
}

// Serialisation borrows the parts, so saving needs no copy of the world.
// Rust: a struct holding references needs a lifetime parameter 'a: it can't outlive what it borrows.
#[derive(Serialize)]
struct PlanetRef<'a> {
    world: &'a World,
    life: Option<&'a Biosphere>,
}

pub fn to_bytes(world: &World, life: Option<&Biosphere>) -> Result<Vec<u8>, SaveError> {
    let packed = rmp_serde::to_vec_named(&PlanetRef { world, life })
        .map_err(|e| SaveError::Encode(e.to_string()))?;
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
    // Rust: match on the version byte; `1 =>` matches that literal value.
    match bytes[3] {
        // Milestone 1 saves: world only.
        1 => Ok(Planet { world: worldgen::save::from_bytes(bytes)?, life: None }),
        VERSION => {
            let packed = zstd::decode_all(&bytes[4..]).map_err(|e| SaveError::Decode(e.to_string()))?;
            let planet: Planet = rmp_serde::from_slice(&packed).map_err(|e| SaveError::Decode(e.to_string()))?;
            let n = planet.world.grid.len();
            if planet.world.elevation.len() != n || planet.world.feature_of.len() != n {
                return Err(SaveError::Decode("grid size mismatch".into()));
            }
            // Every living species needs a population map of the right size, or indexing would panic.
            if let Some(b) = &planet.life {
                let ok = b.plants.len() == crate::env::COUNT
                    && b.species.iter().all(|s| !s.is_alive() || s.pop.len() == crate::env::COUNT);
                if !ok {
                    return Err(SaveError::Decode("life data size mismatch".into()));
                }
            }
            Ok(planet)
        }
        v => Err(SaveError::UnsupportedVersion(v)),
    }
}

/// Writes atomically (temp file + rename) so a crash never corrupts a save.
pub fn save_file(path: &Path, world: &World, life: Option<&Biosphere>) -> Result<(), SaveError> {
    let bytes = to_bytes(world, life)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("gsw.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Loads a save. Life's environment still has to be rebuilt with
/// [`Biosphere::refresh_env`] before it can tick.
pub fn load_file(path: &Path) -> Result<Planet, SaveError> {
    from_bytes(&std::fs::read(path)?)
}
