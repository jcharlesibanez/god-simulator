//! Requests for the local language model: names for cultures, polities,
//! settlements and materials, names and descriptions for inventions, and
//! prose for notable chronicle entries.
//!
//! The simulation never waits for answers. Everything gets a procedural
//! name and template text at once; requests queue up here and the game
//! sends them to the model one at a time, applying answers as they come
//! (this module builds the prompts and applies the replies, and does no
//! networking itself). Names the player chose are never replaced.

use crate::chronicle::TURNING;
use crate::land::NO_CELL;
use crate::settle::Kind;
use crate::{Civ, NONE};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use life::Biosphere;
use worldgen::World;

/// Something to ask the language model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    Culture(u32),
    Polity(u32),
    Settlement(u32),
    Material { culture: u32, material: u32 },
    Invention(u32),
    /// Prose for a chronicle entry (by entry id).
    Entry(u64),
}

/// A prompt, and the string fields the reply must have (name, what it's for).
#[derive(Clone, Debug)]
pub struct Prompt {
    pub system: String,
    pub user: String,
    pub fields: Vec<(&'static str, &'static str)>,
}

/// Most requests kept waiting; beyond this the least important are dropped.
const MAX_ASKS: usize = 400;

const SYSTEM: &str = "You are the chronicler of an imagined world in a god game. You name things and write brief history in the plain, \
evocative voice of an old atlas. Never use real-world names of peoples, places, gods, metals, stones, plants, animals or technologies \
(no iron, bronze, copper, gold, flint, obsidian, clay, wheat, rice, horse, cattle, Rome, Egypt...). Describe materials by what they are \
like, and invent proper names that sound like the sample words of the people's own language. Keep to the facts you are given. \
Reply with JSON only.";

impl Civ {
    /// Queues a request (once).
    pub fn ask(&mut self, a: Ask) {
        if self.asks.contains(&a) {
            return;
        }
        self.asks.push(a);
        if self.asks.len() > MAX_ASKS {
            // Drop the least important, newest first.
            // Rust: `rposition` searches from the back; `max` over priorities finds what to drop.
            let worst = self.asks.iter().map(|&x| self.priority(x)).max().unwrap_or(0);
            if let Some(k) = self.asks.iter().rposition(|&x| self.priority(x) == worst) {
                self.asks.remove(k);
            }
        }
    }

    /// Lower is sooner.
    fn priority(&self, a: Ask) -> u8 {
        match a {
            Ask::Material { .. } => 0,
            Ask::Invention(_) => 1,
            Ask::Culture(_) => 2,
            Ask::Polity(_) => 3,
            Ask::Settlement(s) => {
                if self.settlements.get(s as usize).is_some_and(|s| s.kind() >= Kind::Town) { 4 } else { 6 }
            }
            Ask::Entry(id) => {
                if self.entry(id).is_some_and(|e| e.importance >= TURNING) { 4 } else { 5 }
            }
        }
    }

    /// Takes the most urgent request still worth asking.
    pub fn next_ask(&mut self) -> Option<Ask> {
        loop {
            // Rust: `enumerate().min_by_key(..)` finds the index of the lowest priority (the first one on ties).
            let (k, _) = self.asks.iter().enumerate().min_by_key(|&(k, &a)| (self.priority(a), k))?;
            let a = self.asks.remove(k);
            if self.still_wanted(a) {
                return Some(a);
            }
        }
    }

    /// Requests waiting.
    pub fn asks_waiting(&self) -> usize {
        self.asks.len()
    }

    // Whether a request still makes sense: the thing exists, still matters, and the player hasn't named it.
    fn still_wanted(&self, a: Ask) -> bool {
        match a {
            Ask::Culture(c) => self.cultures.get(c as usize).is_some_and(|c| !c.custom_name && !c.llm && c.vanished.is_none()),
            Ask::Polity(p) => self.polities.get(p as usize).is_some_and(|p| !p.custom_name && !p.llm && p.alive()),
            Ask::Settlement(s) => self.settlements.get(s as usize).is_some_and(|s| !s.custom_name && !s.llm && s.alive()),
            Ask::Material { culture, material } => self.cultures.get(culture as usize).and_then(|c| c.names.get(&material)).is_some_and(|n| !n.llm),
            Ask::Invention(i) => self.inventions.get(i as usize).is_some_and(|i| !i.custom_name && !i.llm),
            // Prose for old news isn't worth the wait (turning points always are).
            Ask::Entry(id) => self.entry(id).is_some_and(|e| e.prose.is_none() && (e.importance >= TURNING || self.year.saturating_sub(e.year) < 150)),
        }
    }

    // A few lines about a culture: who they are, how their language sounds, where they live.
    fn culture_context(&self, ci: u32, world: &World, life: &Biosphere) -> String {
        let mut s = String::new();
        let Some(c) = self.cultures.get(ci as usize) else { return s };
        let sp = &life.species[self.people as usize];
        let desc = sp.people.as_deref().map(|p| p.description.trim().to_string()).filter(|d| !d.is_empty());
        // Rust: `writeln!` (from std::fmt::Write) appends a formatted line to a String; `let _ =` ignores the (infallible) Result.
        let _ = writeln!(s, "The species: the {}{}.", sp.name, desc.map(|d| format!(", {d}")).unwrap_or_default());
        let t = &sp.traits;
        let _ = writeln!(
            s,
            "Their nature: {} kg, {}% meat in their diet, {}{}.",
            t.mass_kg.round(),
            (t.carnivory * 100.0).round(),
            if t.sociality > 0.6 { "living in close bands" } else { "living in small groups" },
            if t.flight { ", winged" } else { "" }
        );
        let _ = writeln!(s, "This people: the {} (current name). Sample words of their language: {}.", c.name, c.language.sample(6).join(", "));
        let home = c.home as usize;
        let land = self.land_names.get(&self.land.landmass[home]).cloned().unwrap_or_else(|| "an unnamed land".into());
        let flora = self.land.flora[home].map_or("barren country", |f| f.phrase());
        let _ = writeln!(s, "They live in {flora} on {land}, around {:.0} °C.", self.land.temp[home]);
        if let Some(p) = c.parent.and_then(|p| self.cultures.get(p as usize)) {
            let _ = writeln!(s, "They grew apart from the {}.", p.name);
        }
        let _ = world;
        s
    }

    /// The prompt for a request (None if it no longer applies).
    pub fn prompt(&self, a: Ask, world: &World, life: &Biosphere) -> Option<Prompt> {
        let name_fields = vec![("name", "the name"), ("meaning", "what the name means in English, 2 to 5 words")];
        let mut u = String::new();
        let fields = match a {
            Ask::Culture(ci) => {
                let c = self.cultures.get(ci as usize)?;
                u.push_str(&self.culture_context(ci, world, life));
                let _ = write!(u, "Give this people a name for themselves in their own language (one word, capitalised), in place of the draft \"{}\".", c.name);
                name_fields
            }
            Ask::Polity(pi) => {
                let p = self.polities.get(pi as usize)?;
                u.push_str(&self.culture_context(p.culture, world, life));
                let cap = self.settlements.get(p.capital as usize).map_or("?", |s| s.name.as_str());
                let peoples = self.peoples_of(pi);
                let _ = write!(
                    u,
                    "Name the polity ruled from the {} of {cap}: a {} of {} settlements. Give its name as an atlas would print it, at most three \
                     words: either one invented word in their language (like \"Vashkeren\"), or one invented word with one English title word \
                     (like \"Vashkeren League\" or \"the Vashkeren Compact\"). No parentheses, no \"of the\". Draft name: \"{}\".",
                    self.settlements.get(p.capital as usize).map_or("town", |s| s.kind().label()).to_lowercase(),
                    p.rank(peoples).to_lowercase(),
                    p.towns.max(1),
                    p.name
                );
                name_fields
            }
            Ask::Settlement(si) => {
                let s = self.settlements.get(si as usize)?;
                let ci = if s.culture == NONE { 0 } else { s.culture };
                u.push_str(&self.culture_context(ci, world, life));
                let r = s.region as usize;
                let mut site = Vec::new();
                if self.land.river[r] > 0.2 {
                    site.push("by a river");
                }
                if self.land.coast[r] > 0.1 {
                    site.push("on the coast");
                }
                if self.land.rugged[r] > 0.3 {
                    site.push("in hill country");
                }
                let _ = write!(
                    u,
                    "Name a {} of theirs{}{}. One invented word in their language, capitalised. Draft name: \"{}\".",
                    s.kind().label().to_lowercase(),
                    if site.is_empty() { "" } else { " " },
                    site.join(" and "),
                    s.name
                );
                name_fields
            }
            Ask::Material { culture, material } => {
                let m = self.materials.list.get(material as usize)?;
                u.push_str(&self.culture_context(culture, world, life));
                let _ = write!(
                    u,
                    "They have begun to use {}. What do they call it? Give one lower-case word in their language, and how they would describe it \
                     in 8 to 18 English words (without real-world material names).",
                    m.what
                );
                vec![("name", "their word for it"), ("description", "how they describe it")]
            }
            Ask::Invention(ii) => {
                let inv = self.inventions.get(ii as usize)?;
                u.push_str(&self.culture_context(inv.culture, world, life));
                let mats: Vec<String> = inv
                    .materials
                    .iter()
                    .map(|&m| format!("{} ({})", self.material_name(inv.culture as usize, m), self.materials.get(m).what))
                    .collect();
                let effects: Vec<&str> = inv.effects.iter().filter(|e| e.1 > 0.0).map(|e| e.0.label()).collect();
                let _ = write!(
                    u,
                    "They have come up with something new: {}. Made with: {}. They wanted {}. It improves: {}. \
                     Name it in 2 to 4 words (English, or a word of their language plus English; their material names may appear) \
                     and describe in one sentence of at most 30 words what it is and how it is made or used.",
                    inv.technique.gloss(),
                    mats.join("; "),
                    inv.need.phrase(),
                    effects.join(", ").to_lowercase()
                );
                vec![("name", "the invention's name"), ("description", "one sentence")]
            }
            Ask::Entry(id) => {
                let e = self.entry(id)?;
                if let Some(ci) = self.entry_culture(e) {
                    u.push_str(&self.culture_context(ci, world, life));
                }
                let _ = write!(
                    u,
                    "Write this event as one or two sentences (at most 45 words) for the chronicle, keeping every name exactly as given, \
                     without mentioning the year or inventing other events: {}",
                    self.entry_text(e)
                );
                vec![("text", "the chronicle entry")]
            }
        };
        Some(Prompt { system: SYSTEM.to_string(), user: u, fields })
    }

    /// Applies the model's reply (field name → text) to a request.
    pub fn answer(&mut self, a: Ask, reply: &[(String, String)]) {
        // Rust: a closure that finds a field in the reply and cleans it up (None if missing or empty).
        let get = |k: &str, max: usize| -> Option<String> {
            let v = reply.iter().find(|(f, _)| f == k)?.1.trim().trim_matches(|c| c == '"' || c == '\'' || c == '.').trim().to_string();
            // Names must be short and decent; prose just short.
            let bad = k == "name" && crate::language::unfortunate(&v);
            if v.is_empty() || v.chars().count() > max || bad { None } else { Some(v) }
        };
        match a {
            Ask::Culture(ci) => {
                if let (Some(c), Some(name)) = (self.cultures.get_mut(ci as usize), get("name", 24))
                    && !c.custom_name {
                        c.name = name;
                        c.meaning = get_meaning(reply);
                        c.llm = true;
                    }
            }
            Ask::Polity(pi) => {
                // Atlas-style names only: short, no brackets or long phrases.
                let name = get("name", 32).filter(|n| !n.contains(['(', ')', ',', ':']) && n.split_whitespace().count() <= 3);
                if let (Some(p), Some(name)) = (self.polities.get_mut(pi as usize), name)
                    && !p.custom_name {
                        p.name = name;
                        p.meaning = get_meaning(reply);
                        p.llm = true;
                    }
                self.borders += 1;
            }
            Ask::Settlement(si) => {
                if let (Some(s), Some(name)) = (self.settlements.get_mut(si as usize), get("name", 24))
                    && !s.custom_name {
                        s.name = name;
                        s.meaning = get_meaning(reply);
                        s.llm = true;
                    }
            }
            Ask::Material { culture, material } => {
                let Some(name) = get("name", 24) else { return };
                let what = get("description", 200).unwrap_or_default();
                if let Some(n) = self.cultures.get_mut(culture as usize).and_then(|c| c.names.get_mut(&material)) {
                    n.name = name.to_lowercase();
                    n.what = what;
                    n.llm = true;
                }
                // Inventions still under their placeholder names pick up the new word.
                for k in 0..self.inventions.len() {
                    let inv = &self.inventions[k];
                    if inv.culture != culture || inv.llm || inv.custom_name || !inv.materials.contains(&material) {
                        continue;
                    }
                    let t = inv.technique;
                    let main = inv.materials[t.main_slot().min(inv.materials.len() - 1)];
                    let mname = self.material_name(culture as usize, main);
                    let what = self.materials.get(main).what.clone();
                    let inv = &mut self.inventions[k];
                    inv.name = t.noun().replace("{}", &mname);
                    inv.description = format!("{}, using {mname} ({what}).", crate::language::capitalise(t.gloss()));
                }
            }
            Ask::Invention(ii) => {
                if let (Some(inv), Some(name)) = (self.inventions.get_mut(ii as usize), get("name", 48))
                    && !inv.custom_name {
                        inv.name = name;
                        if let Some(d) = get("description", 300) {
                            inv.description = d;
                        }
                        inv.llm = true;
                    }
            }
            Ask::Entry(id) => {
                let Some(text) = get("text", 400) else { return };
                if let Ok(k) = self.chronicle.binary_search_by_key(&id, |e| e.id) {
                    // Keep the closing full stop the cleanup trimmed off.
                    self.chronicle[k].prose = Some(format!("{text}."));
                }
            }
        }
        self.changes += 1;
    }

    /// The culture an entry is mainly about, for its prompt's context.
    fn entry_culture(&self, e: &crate::Entry) -> Option<u32> {
        use crate::EntryKind::*;
        let of_polity = |p: u32| self.polities.get(p as usize).map(|p| p.culture);
        match &e.kind {
            Arrival { cultures } => cultures.first().copied(),
            Invention { invention, .. } => self.inventions.get(*invention as usize).map(|i| i.culture),
            Learned { culture, .. } | Crossing { culture, .. } | Vanished { culture } | Forgot { culture, .. } => Some(*culture),
            Inspired { invention, .. } => self.inventions.get(*invention as usize).map(|i| i.culture),
            Split { child, .. } => Some(*child),
            FirstVillage { settlement } | Grew { settlement, .. } | Abandoned { settlement } => self.settlements.get(*settlement as usize).map(|s| s.culture),
            Founded { polity } | BrokeAway { polity, .. } | Union { polity, .. } | Fell { polity, .. } => of_polity(*polity),
            War { attacker, .. } => of_polity(*attacker),
            Peace { a, .. } | Trade { a, .. } => of_polity(*a),
            Captured { by, .. } => of_polity(*by),
            Progress { leader, .. } => (*leader != NONE).then_some(*leader),
        }
    }

    /// How many peoples live in a polity's land.
    pub fn peoples_of(&self, pid: u32) -> usize {
        let mut seen: Vec<u32> = Vec::new();
        for r in 0..life::env::COUNT {
            if self.owner[r] == pid && self.culture_of[r] != NONE && !seen.contains(&self.culture_of[r]) {
                seen.push(self.culture_of[r]);
            }
        }
        seen.len()
    }

    /// The world cell of a culture's heartland, for centring the map.
    pub fn culture_cell(&self, ci: u32) -> Option<u32> {
        let r = self.cultures.get(ci as usize)?.home as usize;
        self.land.site.get(r).copied().filter(|&s| s != NO_CELL)
    }
}

// The "meaning" field of a reply, cleaned up (empty if missing).
fn get_meaning(reply: &[(String, String)]) -> String {
    reply
        .iter()
        .find(|(f, _)| f == "meaning")
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .filter(|v| v.chars().count() <= 60)
        .unwrap_or_default()
}
