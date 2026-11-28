//! The chronicle: what happened, when and where.
//!
//! Every entry has a plain text made from templates (always available) and,
//! for notable ones, prose written later by the local language model. The
//! template text is built when it is shown, from the current names, so
//! renaming a city or a polity renames it throughout history too.

use crate::settle::Kind;
use crate::Civ;
use serde::{Deserialize, Serialize};

/// How much an entry matters.
pub const MINOR: u8 = 0;
/// Worth a line of prose.
pub const NOTABLE: u8 = 1;
/// A turning point of history: the game can pause on it.
pub const TURNING: u8 = 2;

/// What happened.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EntryKind {
    /// The people came into the world, as these cultures.
    Arrival { cultures: Vec<u32> },
    /// A culture invented something (`first`: nobody anywhere had used this technique before).
    Invention { invention: u32, first: bool },
    /// A culture learned an invention from another.
    Learned { invention: u32, culture: u32, from: u32 },
    /// A culture took up another's idea (`source`) but made it its own way: `invention`.
    Inspired { invention: u32, source: u32, from: u32 },
    /// A culture lost a craft.
    Forgot { culture: u32, technique: crate::tech::Technique, cause: crate::spread::Loss },
    /// Part of a culture grew apart into a new one.
    Split { parent: u32, child: u32 },
    /// A culture crossed the sea to a new land.
    Crossing { culture: u32, land: String },
    /// A culture's first permanent village.
    FirstVillage { settlement: u32 },
    /// A settlement grew into a bigger kind of place.
    Grew { settlement: u32, kind: Kind },
    Abandoned { settlement: u32 },
    Founded { polity: u32 },
    BrokeAway { polity: u32, from: u32 },
    Union { polity: u32, absorbed: u32 },
    War { attacker: u32, defender: u32 },
    Peace { a: u32, b: u32 },
    Captured { by: u32, settlement: u32, from: u32 },
    Fell { polity: u32, to: u32 },
    Trade { a: u32, b: u32 },
    Vanished { culture: u32 },
    /// The century report: inventions made since `since`, rungs of progress
    /// reached for the first time anywhere (track, rung, culture), and the most
    /// advanced people.
    Progress {
        since: u64,
        inventions: u32,
        reached: Vec<(crate::progress::Track, u8, u32)>,
        leader: u32,
        /// The lead passed to `leader` since the last report.
        #[serde(default)]
        new_leader: bool,
    },
}

/// One line of history.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Never reused, so the language model's answer can find it later.
    pub id: u64,
    pub year: u64,
    pub kind: EntryKind,
    pub importance: u8,
    /// A world cell to centre the map on, if the entry has a place.
    pub place: Option<u32>,
    /// Written by the language model.
    pub prose: Option<String>,
}

/// Most entries kept (the oldest minor ones go first).
pub const MAX_ENTRIES: usize = 6000;

impl Civ {
    /// Adds an entry and returns its id. Notable ones are queued for prose.
    pub fn record(&mut self, kind: EntryKind, importance: u8, place: Option<u32>) -> u64 {
        let id = self.next_entry;
        self.next_entry += 1;
        self.chronicle.push(Entry { id, year: self.year, kind, importance, place, prose: None });
        if importance >= NOTABLE {
            self.ask(crate::asks::Ask::Entry(id));
        }
        if importance >= TURNING {
            self.turning.push(id);
        }
        if self.chronicle.len() > MAX_ENTRIES {
            // Drop the oldest minor entry if there is one, else the oldest notable one; turning points stay.
            // Rust: `position` finds the first index where the closure is true; `or_else` tries a second search.
            let k = self
                .chronicle
                .iter()
                .position(|e| e.importance == MINOR)
                .or_else(|| self.chronicle.iter().position(|e| e.importance == NOTABLE))
                .unwrap_or(0);
            self.chronicle.remove(k);
        }
        id
    }

    /// The entry with this id, if it's still kept.
    pub fn entry(&self, id: u64) -> Option<&Entry> {
        // Entries are kept in id order, so a binary search finds one quickly.
        // Rust: binary_search_by_key returns Ok(index) when found; `.ok()` turns that into an Option.
        let k = self.chronicle.binary_search_by_key(&id, |e| e.id).ok()?;
        self.chronicle.get(k)
    }

    /// The template text of an entry, with today's names.
    pub fn entry_text(&self, e: &Entry) -> String {
        let c = |id: u32| self.cultures.get(id as usize).map_or("?", |c| c.name.as_str());
        let p = |id: u32| self.polities.get(id as usize).map_or("?", |p| p.name.as_str());
        let s = |id: u32| self.settlements.get(id as usize).map_or("?", |s| s.name.as_str());
        let inv = |id: u32| self.inventions.get(id as usize);
        // Rust: `match &e.kind` borrows the kind; each arm's pattern binds references to its fields.
        match &e.kind {
            EntryKind::Arrival { cultures } => {
                let names: Vec<&str> = cultures.iter().map(|&k| c(k)).collect();
                if names.len() == 1 {
                    format!("The {} came into the world.", names[0])
                } else {
                    format!("The people came into the world as the {}.", join_and(&names))
                }
            }
            EntryKind::Invention { invention, first } => match inv(*invention) {
                Some(i) => {
                    let tail = if *first { ", the first people anywhere to do so" } else { "" };
                    format!("The {} took up {}{}: {}.", c(i.culture), i.technique.name(), tail, i.name)
                }
                None => "Something was invented.".into(),
            },
            EntryKind::Learned { invention, culture, from } => match inv(*invention) {
                Some(i) => format!("The {} learned {} from the {}.", c(*culture), i.name, c(*from)),
                None => "Knowledge spread.".into(),
            },
            EntryKind::Inspired { invention, source, from } => match (inv(*invention), inv(*source)) {
                (Some(i), Some(src)) => format!("Hearing of the {} and their {}, the {} made their own: {}.", c(*from), src.name, c(i.culture), i.name),
                _ => "An idea spread.".into(),
            },
            EntryKind::Forgot { culture, technique, cause } => {
                use crate::spread::Loss;
                let why = match cause {
                    Loss::Isolation => "Too few and too cut off to keep it alive",
                    Loss::Collapse => "Amid their decline",
                    Loss::Conquest => "Conquered and scattered",
                };
                format!("{why}, the {} lost the art of {}.", c(*culture), technique.name())
            }
            EntryKind::Split { parent, child } => format!("The {} grew apart from the {} and became a people of their own.", c(*child), c(*parent)),
            EntryKind::Crossing { culture, land } => format!("The {} crossed the sea to {}.", c(*culture), land),
            EntryKind::FirstVillage { settlement } => {
                let cu = self.settlements.get(*settlement as usize).map_or(0, |x| x.culture);
                format!("The {} built their first lasting village, {}.", c(cu), s(*settlement))
            }
            EntryKind::Grew { settlement, kind } => format!("{} grew into {}.", s(*settlement), kind.article()),
            EntryKind::Abandoned { settlement } => format!("{} was abandoned.", s(*settlement)),
            EntryKind::Founded { polity } => {
                let cap = self.polities.get(*polity as usize).map(|x| x.capital);
                match cap {
                    Some(k) => format!("{} was founded, ruled from {}.", p(*polity), s(k)),
                    None => format!("{} was founded.", p(*polity)),
                }
            }
            EntryKind::BrokeAway { polity, from } => format!("{} broke away from {}.", p(*polity), p(*from)),
            EntryKind::Union { polity, absorbed } => format!("{} joined {}.", p(*absorbed), p(*polity)),
            EntryKind::War { attacker, defender } => format!("{} went to war with {}.", p(*attacker), p(*defender)),
            EntryKind::Peace { a, b } => format!("{} and {} made peace.", p(*a), p(*b)),
            EntryKind::Captured { by, settlement, from } => format!("{} took {} from {}.", p(*by), s(*settlement), p(*from)),
            EntryKind::Fell { polity, to } if *to == crate::NONE => format!("{} fell apart.", p(*polity)),
            EntryKind::Fell { polity, to } => format!("{} fell to {}.", p(*polity), p(*to)),
            EntryKind::Trade { a, b } => format!("{} and {} began to trade.", p(*a), p(*b)),
            EntryKind::Vanished { culture } => format!("The last of the {} were gone.", c(*culture)),
            EntryKind::Progress { since, inventions, reached, leader, new_leader } => self.progress_text(*since, *inventions, reached, *leader, *new_leader),
        }
    }

    /// The prose if the language model has written it, else the template text.
    pub fn entry_display(&self, e: &Entry) -> String {
        // Rust: `clone()` copies the String out of the Option<String>, `unwrap_or_else` falls back lazily.
        e.prose.clone().unwrap_or_else(|| self.entry_text(e))
    }

    /// Whether an entry concerns a polity (for the inspector's history).
    pub fn entry_involves_polity(&self, e: &Entry, pid: u32) -> bool {
        let in_s = |sid: u32| self.settlements.get(sid as usize).is_some_and(|s| self.owner_of_settlement(s.id) == Some(pid));
        match &e.kind {
            EntryKind::Founded { polity } => *polity == pid,
            EntryKind::BrokeAway { polity, from } => *polity == pid || *from == pid,
            EntryKind::Union { polity, absorbed } => *polity == pid || *absorbed == pid,
            EntryKind::War { attacker, defender } => *attacker == pid || *defender == pid,
            EntryKind::Peace { a, b } | EntryKind::Trade { a, b } => *a == pid || *b == pid,
            EntryKind::Captured { by, from, .. } => *by == pid || *from == pid,
            EntryKind::Fell { polity, to } => *polity == pid || *to == pid,
            EntryKind::Grew { settlement, .. } | EntryKind::FirstVillage { settlement } => in_s(*settlement),
            _ => false,
        }
    }

    /// Whether an entry concerns a culture.
    pub fn entry_involves_culture(&self, e: &Entry, cid: u32) -> bool {
        match &e.kind {
            EntryKind::Arrival { cultures } => cultures.contains(&cid),
            EntryKind::Invention { invention, .. } => self.inventions.get(*invention as usize).is_some_and(|i| i.culture == cid),
            EntryKind::Learned { culture, from, .. } => *culture == cid || *from == cid,
            EntryKind::Inspired { invention, from, .. } => *from == cid || self.inventions.get(*invention as usize).is_some_and(|i| i.culture == cid),
            EntryKind::Forgot { culture, .. } => *culture == cid,
            EntryKind::Split { parent, child } => *parent == cid || *child == cid,
            EntryKind::Crossing { culture, .. } | EntryKind::Vanished { culture } => *culture == cid,
            EntryKind::FirstVillage { settlement } => self.settlements.get(*settlement as usize).is_some_and(|s| s.culture == cid),
            EntryKind::Founded { polity } => self.polities.get(*polity as usize).is_some_and(|p| p.culture == cid),
            EntryKind::Progress { reached, leader, .. } => *leader == cid || reached.iter().any(|r| r.2 == cid),
            _ => false,
        }
    }
}

/// "a", "a and b", "a, b and c".
pub fn join_and(items: &[&str]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].to_string(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}
