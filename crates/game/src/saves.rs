//! Save slots under the user's data directory.

// Rust: PathBuf is an owned, growable file path (like String is for text).
use std::path::PathBuf;
use std::time::SystemTime;

pub fn save_dir() -> PathBuf {
    // Platform data folder (~/.local/share/god-simulator on Linux); falls back to ./saves.
    // Platform data folder (~/.local/share/god-simulator on Linux); falls back to ./saves.
    directories::ProjectDirs::from("", "", "god-simulator")
        // Rust: ProjectDirs::from returns an Option; unwrap_or_else supplies a fallback by running a closure only when it's None.
        .map(|d| d.data_dir().join("saves"))
        .unwrap_or_else(|| PathBuf::from("saves"))
}

pub struct SaveEntry {
    pub name: String,
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

/// Lists `*.gsw` files, newest first.
pub fn list() -> Vec<SaveEntry> {
    let mut out = Vec::new();
    // Rust: `if let Ok(..)` quietly ignores the error case (e.g. the folder doesn't exist yet).
    if let Ok(rd) = std::fs::read_dir(save_dir()) {
        // Rust: read_dir yields Result entries; flatten() skips the Errs and unwraps the Oks.
        for e in rd.flatten() {
            let path = e.path();
            // Only .gsw files are saves.
            // Only .gsw files are saves.
            if path.extension().and_then(|s| s.to_str()) != Some("gsw") {
                continue;
            }
            let meta = e.metadata().ok();
            out.push(SaveEntry {
                // Rust: to_string_lossy() handles file names that aren't valid UTF-8; into_owned() makes the result an owned String.
                name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                modified: meta.as_ref().and_then(|m| m.modified().ok()),
                // Rust: `path` is moved into the struct last, after the lines that borrow it — the order matters to the borrow checker.
                size: meta.map(|m| m.len()).unwrap_or(0),
                path,
            });
        }
    }
    // Newest first.
    // Rust: sort_by_key sorts by a key the closure extracts; std::cmp::Reverse flips the order to descending.
    out.sort_by_key(|e| std::cmp::Reverse(e.modified));
    out
}

/// Turns user input into a safe file stem.
pub fn sanitize(name: &str) -> String {
    // Rust: collect() can build a String straight from an iterator of chars.
    let s: String = name
        .trim()
        .chars()
        // Replace anything that isn't a letter, digit, dash, underscore or space.
        // Replace anything that isn't a letter, digit, dash, underscore or space.
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let s = s.trim().to_string();
    // Never return an empty file name.
    // Never return an empty file name.
    if s.is_empty() { "world".into() } else { s }
}

// Full path for a save name.
// Full path for a save name.
pub fn path_for(name: &str) -> PathBuf {
    save_dir().join(format!("{}.gsw", sanitize(name)))
}

// Human-friendly "how long ago" for the save list.
// Human-friendly "how long ago" for the save list.
pub fn ago(t: Option<SystemTime>) -> String {
    // Rust: let-else: unpack the Option, or run the else block, which must leave the function.
    let Some(t) = t else { return String::new() };
    // Seconds since t (0 if the clock went backwards).
    // Seconds since t (0 if the clock went backwards).
    let secs = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        // Rust: match arms can be ranges; `..` excludes the end, so 60 goes to the next arm.
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}
