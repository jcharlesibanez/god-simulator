//! Save files: `GSW` magic + format version + zstd-compressed MessagePack.

use crate::World;
use std::fmt;
use std::path::Path;

// File signature, so we can reject non-save files early.
// Rust: b"..." is a byte-string literal: a &[u8; N] rather than text.
const MAGIC: &[u8; 3] = b"GSW";
// Bump when the World layout changes incompatibly.
const VERSION: u8 = 1;

#[derive(Debug)]
// Rust: an enum whose variants carry data — Io holds the underlying error, Encode a message. This is Rust's usual way of modelling the different errors a function can return.
pub enum SaveError {
    Io(std::io::Error),
    Encode(String),
    Decode(String),
    NotASave,
    UnsupportedVersion(u8),
}

// Rust: implementing Display defines how the error prints with {} (e.g. in toasts). write! is like format! but writes into the formatter.
impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Rust: `SaveError::Io(e)` matches that variant and binds its contents to e. {e} in a format string inserts the variable e.
            SaveError::Io(e) => write!(f, "file error: {e}"),
            SaveError::Encode(e) => write!(f, "could not encode world: {e}"),
            SaveError::Decode(e) => write!(f, "save file is corrupt: {e}"),
            SaveError::NotASave => write!(f, "not a God Simulator save file"),
            SaveError::UnsupportedVersion(v) => write!(f, "save format v{v} is not supported"),
        }
    }
}

// Rust: marks SaveError as a standard error type; the default methods are fine, so the body is empty.
impl std::error::Error for SaveError {}

// Lets `?` turn I/O errors into SaveError automatically.
impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> Self {
        SaveError::Io(e)
    }
}

// Rust: Result<T, E> is either Ok(T) or Err(E). Rust has no exceptions; errors are ordinary return values.
pub fn to_bytes(world: &World) -> Result<Vec<u8>, SaveError> {
    // Serialise to MessagePack with field names (so adding fields later stays readable).
    // Rust: map_err converts the library's error into ours; `?` then returns early with Err if it failed, otherwise unwraps the Ok value.
    let packed = rmp_serde::to_vec_named(world).map_err(|e| SaveError::Encode(e.to_string()))?;
    // Compress at zstd level 3 (fast, good ratio).
    // Rust: here `?` converts io::Error → SaveError automatically using the From impl above.
    let compressed = zstd::encode_all(&packed[..], 3)?;
    let mut out = Vec::with_capacity(compressed.len() + 4);
    // Layout: 3-byte magic, 1-byte version, then the compressed payload.
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&compressed);
    // Rust: wrap the success value in Ok.
    Ok(out)
}

pub fn from_bytes(bytes: &[u8]) -> Result<World, SaveError> {
    // Check the header before trying to decode anything.
    // Rust: `..3` is a range from the start; comparing slices with != compares their contents.
    if bytes.len() < 4 || &bytes[..3] != MAGIC {
        return Err(SaveError::NotASave);
    }
    if bytes[3] != VERSION {
        return Err(SaveError::UnsupportedVersion(bytes[3]));
    }
    // Decompress, then deserialise.
    let packed = zstd::decode_all(&bytes[4..]).map_err(|e| SaveError::Decode(e.to_string()))?;
    // Rust: the type annotation tells from_slice (a generic function) which type to deserialise into.
    let world: World =
        rmp_serde::from_slice(&packed).map_err(|e| SaveError::Decode(e.to_string()))?;
    // Sanity check: per-cell arrays must match the grid, or later indexing would panic.
    if world.elevation.len() != world.grid.len() || world.feature_of.len() != world.grid.len() {
        return Err(SaveError::Decode("grid size mismatch".into()));
    }
    Ok(world)
}

/// Writes atomically (temp file + rename) so a crash never corrupts a save.
// Rust: Path is a borrowed file path (PathBuf is the owned version). Result<(), E> means "nothing to return on success".
pub fn save_file(path: &Path, world: &World) -> Result<(), SaveError> {
    let bytes = to_bytes(world)?;
    // Make sure the saves folder exists.
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Write to a temp file, then rename over the real one (rename is atomic on the same disk).
    let tmp = path.with_extension("gsw.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_file(path: &Path) -> Result<World, SaveError> {
    from_bytes(&std::fs::read(path)?)
}
