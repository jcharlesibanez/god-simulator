//! Save slots under the user's data directory.

use std::path::PathBuf;
use std::time::SystemTime;

pub fn save_dir() -> PathBuf {
    // Platform data folder (~/.local/share/god-simulator on Linux); falls back to ./saves.
    // Platform data folder (~/.local/share/god-simulator on Linux); falls back to ./saves.
    directories::ProjectDirs::from("", "", "god-simulator")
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
    if let Ok(rd) = std::fs::read_dir(save_dir()) {
        for e in rd.flatten() {
            let path = e.path();
            // Only .gsw files are saves.
            // Only .gsw files are saves.
            if path.extension().and_then(|s| s.to_str()) != Some("gsw") {
                continue;
            }
            let meta = e.metadata().ok();
            out.push(SaveEntry {
                name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                modified: meta.as_ref().and_then(|m| m.modified().ok()),
                size: meta.map(|m| m.len()).unwrap_or(0),
                path,
            });
        }
    }
    // Newest first.
    // Newest first.
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// Turns user input into a safe file stem.
pub fn sanitize(name: &str) -> String {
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
    let Some(t) = t else { return String::new() };
    // Seconds since t (0 if the clock went backwards).
    // Seconds since t (0 if the clock went backwards).
    let secs = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}
