//! Progress: what a culture's technology adds up to, in plain words.
//!
//! Technology here is many small inventions rather than a tree, so to see
//! how advanced a people is, their knowledge is read off a few **tracks**:
//! ladders of what they can actually do (cross the sea, fly, write, run
//! engines…). Each rung is a plain condition on the techniques they know
//! and the capabilities those give. A rung can be reached by rival routes
//! (hard ceramics as well as smelted metal, knotted cords as well as
//! writing…); [`route`] names the one a culture took.
//!
//! From the tracks come a culture's summary, a summary of the whole world,
//! a list of yes/no questions ("Can anyone fly?"), the world's **milestones**
//! (the first time anyone reached each rung), and a **century report** in the
//! chronicle every hundred years.

use crate::chronicle::{join_and, EntryKind, MINOR, NOTABLE};
use crate::culture::Culture;
use crate::tech::{Cap, Technique};
use crate::{Civ, NONE};
use serde::{Deserialize, Serialize};

/// One region's width at the equator, in km (life's regions split the globe into 128 columns).
pub const REGION_KM: f32 = 40_075.0 / life::env::RW as f32;

/// What a people's technology lets them do, in ten areas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
// Rust: `#[repr(u8)]` makes each variant a known small number, so `track as usize` indexes arrays.
#[repr(u8)]
pub enum Track {
    Sea,
    Air,
    Land,
    Tools,
    Food,
    Building,
    Knowledge,
    Power,
    Medicine,
    War,
}

pub const TRACKS: usize = 10;

impl Track {
    pub const ALL: [Track; TRACKS] = [
        Track::Sea,
        Track::Air,
        Track::Land,
        Track::Tools,
        Track::Food,
        Track::Building,
        Track::Knowledge,
        Track::Power,
        Track::Medicine,
        Track::War,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Track::Sea => "By sea",
            Track::Air => "By air",
            Track::Land => "Over land",
            Track::Tools => "Tools & metal",
            Track::Food => "Food",
            Track::Building => "Building",
            Track::Knowledge => "Knowledge",
            Track::Power => "Power",
            Track::Medicine => "Medicine",
            Track::War => "War",
        }
    }

    /// The rungs of the ladder, lowest first, as short labels.
    // Rust: `&'static [&'static str]` is a borrowed slice of string literals that live for the whole program.
    pub fn rungs(self) -> &'static [&'static str] {
        match self {
            Track::Sea => &["No boats", "Rafts", "Coastal boats", "Sailing ships", "Ocean-going ships", "Engine ships"],
            Track::Air => &["Grounded", "Balloons", "Flying machines"],
            Track::Land => &["On foot", "Pack beasts", "Riders or carts", "Riders and carts", "Engines"],
            Track::Tools => &["Stone & bone", "Native metal", "Smelted metal", "Forged & alloyed", "Furnace metalwork"],
            Track::Food => &["Foraging", "Herding", "Farming", "Irrigation & ploughs", "Chemistry"],
            Track::Building => &["Camps & huts", "Lasting houses", "Mortar & walls", "Great cities"],
            Track::Knowledge => &["Spoken word", "Writing", "Printing", "Wires"],
            Track::Power => &["Muscle", "Beasts", "Mills", "Engines", "Electricity"],
            Track::Medicine => &["Folk cures", "Remedies", "Remedies & lenses", "Chemistry"],
            Track::War => &["Hunting weapons", "Weapons of war", "Armour & forts", "War machines"],
        }
    }

    /// The same rungs as verb phrases ("they …"), for summaries.
    pub fn phrases(self) -> &'static [&'static str] {
        match self {
            Track::Sea => &[
                "cannot cross open water",
                "raft across rivers and narrow straits",
                "paddle boats along the coasts",
                "sail ships across seas",
                "build ships for the open ocean",
                "drive ships with engines",
            ],
            Track::Air => &["cannot fly", "rise into the air in balloons", "fly in machines of their own making"],
            Track::Land => &["travel on foot", "load pack beasts", "ride beasts or haul wheeled carts", "ride and haul wheeled carts", "travel by engine"],
            Track::Tools => &["work stone, wood and bone", "beat native metal", "smelt metal from rock", "forge and alloy metal", "work metal at furnace heat"],
            Track::Food => &["forage and hunt", "herd beasts", "farm", "farm irrigated and ploughed fields", "farm with the help of chemistry"],
            Track::Building => &["live in camps and huts", "build lasting houses", "build in mortared stone, with walls", "build great cities"],
            Track::Knowledge => &["keep knowledge by word of mouth", "write", "print", "send messages along wires"],
            Track::Power => &["work by muscle alone", "put beasts to work", "harness water and wind with mills", "run engines", "draw electric current"],
            Track::Medicine => &["rely on folk cures", "brew remedies", "brew remedies and grind lenses", "practise chemistry"],
            Track::War => &["fight with hunting weapons", "make weapons of war", "fight in armour, from fortresses", "build machines of war"],
        }
    }

    /// The top rung's number.
    pub fn top(self) -> u8 {
        (self.rungs().len() - 1) as u8
    }
}

/// Which rung of a track a culture stands on: the highest whose condition holds.
pub fn level(c: &Culture, t: Track) -> u8 {
    rungs_met(c, t).iter().rposition(|&b| b).unwrap_or(0) as u8
}

/// For each rung of a track, whether the culture meets its condition. (Rungs
/// aren't strict steps: a people can farm without ever having herded.)
pub fn rungs_met(c: &Culture, t: Track) -> Vec<bool> {
    let has = |x: Technique| c.know.knows(x);
    let cap = |x: Cap| c.know.caps.get(x);
    use Technique::*;
    // Rust: the match is the function's value (no `return` needed); each arm builds one Vec<bool>.
    match t {
        Track::Sea => {
            let b = cap(Cap::Boat);
            vec![true, b >= 0.5 && has(Float), b >= 2.5, b >= 5.0, b >= 9.0, has(Engine) && b >= 8.0]
        }
        Track::Air => vec![true, has(Balloon) || has(Fly), has(Fly)],
        Track::Land => {
            let beasts = has(Tame) && cap(Cap::Haul) >= 0.15;
            let haul = has(Wheel) || has(Sledge);
            vec![true, beasts, has(Ride) || haul, has(Ride) && haul, has(Engine)]
        }
        Track::Tools => vec![
            true,
            has(Hammer),
            has(Smelt) || has(Ceramic),
            has(Smelt) && (has(Forge) || has(Alloy)),
            (has(Forge) || has(Alloy)) && has(Cast) && cap(Cap::Heat) >= 1400.0,
        ],
        Track::Food => vec![
            true,
            has(Tame) || has(Pond),
            has(Plant),
            has(Plant) && (has(Irrigate) || has(Plough) || has(Terrace)),
            has(Plant) && has(Refine),
        ],
        Track::Building => vec![true, has(Raise) || has(Mudbrick), has(Mortar) || has(Fortify), cap(Cap::Shelter) >= 1.3],
        Track::Knowledge => vec![
            true,
            has(Mark) || has(Knot),
            has(Print) || ((has(Signal) || has(Pigeon)) && cap(Cap::Records) >= 0.8),
            has(Current),
        ],
        Track::Power => vec![
            true,
            has(Plough) || has(Breed) || (has(Tame) && cap(Cap::Haul) >= 0.15),
            has(Mill) || has(Clockwork),
            has(Engine),
            has(Current),
        ],
        Track::Medicine => vec![true, has(Remedy), has(Remedy) && has(Lens), has(Refine)],
        Track::War => vec![
            true,
            has(Arm),
            has(Armour) || has(Fortify) || has(Torsion),
            has(Arm) && (has(Engine) || has(Fly) || (has(Incendiary) && has(Refine))),
        ],
    }
}

/// When a culture stands on a rung by a rival route rather than the usual
/// one, its own (label, phrase) for it: "Hard ceramics" instead of "Smelted
/// metal", "Knotted cords" instead of "Writing"…
pub fn route(c: &Culture, t: Track, level: u8) -> Option<(&'static str, &'static str)> {
    let has = |x: Technique| c.know.knows(x);
    use Technique::*;
    // Rust: a match on (track, rung) pairs; `if` guards test which route they took.
    match (t, level) {
        (Track::Land, 2 | 3) if has(Sledge) && !has(Wheel) => Some(if level == 2 && !has(Ride) {
            ("Sledges", "haul sledges over snow and ice")
        } else {
            ("Riders and sledges", "ride, and haul sledges over snow and ice")
        }),
        (Track::Tools, 2) if has(Ceramic) && !has(Smelt) => Some(("Hard ceramics", "fire hard ceramics for their tools")),
        (Track::Food, 1) if has(Pond) && !has(Tame) => Some(("Fish-ponds", "raise fish in ponds")),
        (Track::Food, 3) if has(Terrace) && !has(Irrigate) && !has(Plough) => Some(("Terraced fields", "farm terraced hillsides")),
        (Track::Building, 1) if has(Mudbrick) && !has(Raise) => Some(("Mudbrick houses", "build houses of mudbrick")),
        (Track::Knowledge, 1) if has(Knot) && !has(Mark) => Some(("Knotted cords", "keep records in knotted cords")),
        (Track::Knowledge, 2) if !has(Print) => Some(if has(Signal) {
            ("Signal towers", "send messages across the land by signal towers")
        } else {
            ("Messenger birds", "send messages by trained birds")
        }),
        (Track::Power, 2) if has(Clockwork) && !has(Mill) => Some(("Clockwork", "store work in springs and clockwork")),
        (Track::War, 2) if has(Torsion) && !has(Armour) && !has(Fortify) => Some(("Siege engines", "batter foes with torsion engines")),
        (Track::War, 3) if !has(Engine) && !has(Fly) => Some(("Fire weapons", "fight with fire and powders")),
        _ => None,
    }
}

/// Where a culture stands on one track.
pub struct Standing {
    pub track: Track,
    pub level: u8,
    pub label: String,
    /// Specifics: how far, how hot, with what.
    pub detail: String,
}

/// 1234567 → "1,234,567".
pub fn thousands(v: f64) -> String {
    let s = format!("{v:.0}");
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        // A comma before every group of three digits from the right (not after a minus sign).
        if i > 0 && (s.len() - i).is_multiple_of(3) && !(i == 1 && s.starts_with('-')) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "3.4 million", "52,000", "870".
pub fn approx(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.1} billion", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} million", n / 1e6)
    } else if n >= 1e4 {
        thousands((n / 1000.0).round() * 1000.0)
    } else {
        thousands(n)
    }
}

/// Rounds a distance to a friendly figure.
fn km(regions: f32) -> String {
    let k = regions * REGION_KM;
    let step = if k < 1000.0 { 50.0 } else { 100.0 };
    thousands(((k / step).round() * step) as f64)
}

impl Civ {
    /// The names a culture gives some materials, as "a, b and c" (at most `n`).
    fn mat_names(&self, ci: usize, ids: &[u32], n: usize) -> String {
        let names: Vec<String> = ids.iter().take(n).map(|&m| self.material_name(ci, m)).filter(|s| s != "?").collect();
        // Rust: `iter().map(String::as_str)` borrows each String as &str for join_and.
        join_and(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Where culture `ci` stands on every track, with specifics.
    pub fn standings(&self, ci: u32) -> Vec<Standing> {
        let Some(c) = self.cultures.get(ci as usize) else { return Vec::new() };
        let i = ci as usize;
        let winged = self.traits.flight;
        Track::ALL
            .iter()
            .map(|&t| {
                let l = level(c, t);
                let mut label = route(c, t, l).map_or(t.rungs()[l as usize], |r| r.0).to_string();
                let caps = &c.know.caps;
                let detail = match t {
                    Track::Sea if caps.get(Cap::Boat) > 0.0 => {
                        if l == 0 && winged {
                            label = "Own wings".into();
                        }
                        format!("crossings of up to about {} km", km(caps.get(Cap::Boat)))
                    }
                    Track::Air if l == 0 && winged => {
                        label = "Own wings".into();
                        "they fly short hops on their own wings, but have no flying machines".into()
                    }
                    Track::Tools => {
                        let metals = self.mat_names(i, &c.know.metals, 3);
                        let heat = format!("fire up to {} °C", thousands(caps.get(Cap::Heat) as f64));
                        if metals.is_empty() { heat } else { format!("{metals}; {heat}") }
                    }
                    Track::Food => {
                        let (crops, beasts) = (self.mat_names(i, &c.know.crops, 3), self.mat_names(i, &c.know.beasts, 3));
                        match (crops.is_empty(), beasts.is_empty()) {
                            (false, false) => format!("growing {crops} and keeping {beasts}"),
                            (false, true) => format!("growing {crops}"),
                            (true, false) => format!("keeping {beasts}"),
                            (true, true) => String::new(),
                        }
                    }
                    Track::Land if !c.know.beasts.is_empty() && l >= 1 => format!("with their {}", self.mat_names(i, &c.know.beasts, 2)),
                    Track::Building => {
                        // Their biggest place.
                        let big = self.living_settlements().filter(|s| s.culture == ci).max_by(|a, b| a.pop.total_cmp(&b.pop));
                        big.map_or(String::new(), |s| format!("largest place: {}, {}", s.name, s.kind().article()))
                    }
                    _ => String::new(),
                };
                Standing { track: t, level: l, label, detail }
            })
            .collect()
    }

    /// The age a culture lives in, named after the most telling thing it can do.
    pub fn era(&self, ci: u32) -> &'static str {
        let Some(c) = self.cultures.get(ci as usize) else { return "" };
        use Technique::*;
        // Rust: `find` returns the first (era, technique) pair whose technique is known.
        [
            ("the age of flight", Fly),
            ("the age of current", Current),
            ("the age of engines", Engine),
            ("the age of balloons", Balloon),
            ("the age of clockwork", Clockwork),
            ("the age of print", Print),
            ("the age of metal", Smelt),
            ("the age of fired stone", Ceramic),
            ("the age of letters", Mark),
            ("the age of cords", Knot),
            ("the age of farming", Plant),
            ("the age of herding", Tame),
        ]
        .iter()
        .find(|(_, t)| c.know.knows(*t))
        .map_or("the age of stone", |(e, _)| e)
    }

    /// A paragraph on what a culture can do.
    pub fn culture_summary(&self, ci: u32) -> String {
        let Some(c) = self.cultures.get(ci as usize) else { return String::new() };
        let st = self.standings(ci);
        // Their own route's phrase when they took a rival one.
        let p = |t: Track| {
            let l = st[t as usize].level;
            route(c, t, l).map_or(t.phrases()[l as usize], |r| r.1)
        };
        let d = |t: Track| {
            let s = &st[t as usize].detail;
            if s.is_empty() { String::new() } else { format!(" ({s})") }
        };
        let winged = self.traits.flight;
        let mut out = String::new();
        if c.vanished.is_some() {
            out.push_str(&format!("The {} are gone; at the last they lived in {}. ", c.name, self.era(ci)));
        } else {
            out.push_str(&format!("The {}, about {} strong, live in {}. ", c.name, approx(c.pop), self.era(ci)));
        }
        out.push_str(&format!("They {}{}, {}{} and {}. ", p(Track::Food), d(Track::Food), p(Track::Tools), d(Track::Tools), p(Track::Building)));
        let air = if st[Track::Air as usize].level == 0 && winged { "fly only on their own wings" } else { p(Track::Air) };
        out.push_str(&format!("Over land they {}; at sea they {}{}; and they {}. ", p(Track::Land), p(Track::Sea), d(Track::Sea), air));
        out.push_str(&format!("They {}, {} and {}.", p(Track::Knowledge), p(Track::Power), p(Track::Medicine)));
        out
    }

    /// The most advanced living culture (most techniques, weighted by difficulty; then the most people).
    pub fn leader(&self) -> Option<u32> {
        self.living_cultures()
            .max_by(|a, b| crate::render::tech_level(self, a.id).total_cmp(&crate::render::tech_level(self, b.id)).then(a.pop.total_cmp(&b.pop)))
            .map(|c| c.id)
    }

    /// Living cultures standing at least on rung `at` of a track, most populous first.
    pub fn who_can(&self, t: Track, at: u8) -> Vec<u32> {
        let mut v: Vec<&Culture> = self.living_cultures().filter(|c| level(c, t) >= at).collect();
        v.sort_by(|a, b| b.pop.total_cmp(&a.pop));
        v.iter().map(|c| c.id).collect()
    }

    /// "the A", "the A and the B", "the A, the B and 3 other peoples".
    pub fn peoples_phrase(&self, ids: &[u32]) -> String {
        let names: Vec<String> = ids.iter().take(3).map(|&i| format!("the {}", self.cultures[i as usize].name)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        if ids.len() > 3 {
            format!("{}, {} and {} other peoples", names[0], names[1], ids.len() - 2)
        } else {
            join_and(&names)
        }
    }

    /// A paragraph on how advanced the world's peoples are, taken together.
    pub fn world_summary(&self) -> String {
        let living: Vec<&Culture> = self.living_cultures().collect();
        if living.is_empty() {
            return "No one is left.".into();
        }
        let pop: f64 = living.iter().map(|c| c.pop).sum();
        let mut out = if living.len() == 1 {
            format!("One people, the {}, about {} strong, live in {}. ", living[0].name, approx(pop), self.era(living[0].id))
        } else {
            let lead = self.leader().unwrap_or(living[0].id);
            format!(
                "{} peoples live in the world, about {} in all. The most advanced are the {}, in {}. ",
                living.len(),
                approx(pop),
                self.cultures[lead as usize].name,
                self.era(lead)
            )
        };
        // The headline tracks: the best anyone does, and the next rung nobody has reached.
        // Tracks where nobody has begun are gathered into one closing sentence.
        let mut nobody: Vec<&str> = Vec::new();
        for t in [Track::Sea, Track::Air, Track::Tools, Track::Knowledge, Track::Power] {
            let best = living.iter().map(|c| level(c, t)).max().unwrap_or(0);
            if best == 0 {
                match t {
                    Track::Air if self.traits.flight => out.push_str("No one has built a balloon or a flying machine; they fly only on their own wings. "),
                    Track::Air => out.push_str("No one can fly. "),
                    Track::Sea => out.push_str("No one can cross open water. "),
                    _ => nobody.push(t.phrases()[0]),
                }
                continue;
            }
            let who = self.who_can(t, best);
            let subject = if who.len() == living.len() && living.len() > 1 { "All peoples".to_string() } else { capitalise(&self.peoples_phrase(&who)) };
            out.push_str(&format!("{subject} {}", t.phrases()[best as usize]));
            // Rust: `then(|| ...)` gives Some(value) only when the condition is true.
            match (best < t.top()).then(|| t.phrases()[best as usize + 1]) {
                Some(n) => out.push_str(&format!("; no one yet can {n}. ")),
                None => out.push_str(". "),
            }
        }
        if !nobody.is_empty() {
            let all = if living.len() == 1 { "They still" } else { "All peoples still" };
            out.push_str(&format!("{all} {}.", join_and(&nobody)));
        }
        out.trim_end().to_string()
    }
}

fn capitalise(s: &str) -> String {
    let mut ch = s.chars();
    // Rust: `chars().next()` takes the first character; `as_str()` is what's left after it.
    match ch.next() {
        Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
        None => String::new(),
    }
}

/// The questions the progress window answers, as (question, track, rung).
/// (Several rungs can be reached by rival routes, so the questions name them all.)
pub const QUESTIONS: [(&str, Track, u8); 11] = [
    ("Cross narrow seas?", Track::Sea, 2),
    ("Cross the open ocean?", Track::Sea, 4),
    ("Rise into the air?", Track::Air, 1),
    ("Build flying machines?", Track::Air, 2),
    ("Farm?", Track::Food, 2),
    ("Smelt metal or fire hard ceramics?", Track::Tools, 2),
    ("Keep records (writing or cords)?", Track::Knowledge, 1),
    ("Print, or signal across the land?", Track::Knowledge, 2),
    ("Build great cities?", Track::Building, 3),
    ("Run engines?", Track::Power, 3),
    ("Use electricity?", Track::Power, 4),
];

/// The first time anyone reached a rung of a track.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Milestone {
    pub year: u64,
    pub track: Track,
    pub level: u8,
    pub culture: u32,
}

/// Years between century reports.
pub const REPORT_EVERY: u64 = 100;

impl Civ {
    /// Notes rungs reached for the first time anywhere, and writes the
    /// century report every hundred years. Called every year.
    pub(crate) fn track_progress(&mut self) {
        let fresh = self.progress.len() != TRACKS;
        if fresh {
            // A new history, or a save from before progress was tracked: take today as the baseline.
            self.progress = vec![0; TRACKS];
        }
        for t in Track::ALL {
            // The culture standing highest (the most populous on ties).
            let best = self
                .living_cultures()
                .map(|c| (level(c, t), c.pop, c.id))
                .max_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let Some((l, _, ci)) = best else { continue };
            let was = self.progress[t as usize];
            if l > was {
                self.progress[t as usize] = l;
                if !fresh {
                    // Rust: a range `was + 1..=l` covers every rung passed at once; only those the
                    // culture really meets count (farming without herding skips the herding rung).
                    let met = rungs_met(&self.cultures[ci as usize], t);
                    for k in (was + 1..=l).filter(|&k| met[k as usize]) {
                        self.milestones.push(Milestone { year: self.year, track: t, level: k, culture: ci });
                    }
                }
            }
        }
        let age = self.year.saturating_sub(self.begun);
        if age > 0 && age.is_multiple_of(REPORT_EVERY) {
            let since = self.year - REPORT_EVERY;
            let inventions = self.inventions.iter().filter(|i| i.year > since).count() as u32;
            let reached: Vec<(Track, u8, u32)> =
                self.milestones.iter().filter(|m| m.year > since).map(|m| (m.track, m.level, m.culture)).collect();
            // Did the lead pass to another people since the last report? Only if the newcomer is clearly
            // ahead: peoples who know nearly the same would otherwise swap the title every century.
            let before = self.chronicle.iter().rev().find_map(|e| match e.kind {
                EntryKind::Progress { leader, .. } => Some(leader),
                _ => None,
            });
            let mut leader = self.leader().unwrap_or(NONE);
            let lvl = |c: u32| crate::render::tech_level(self, c);
            if let Some(b) = before
                && b != NONE
                && self.cultures.get(b as usize).is_some_and(|c| c.vanished.is_none())
                && leader != NONE
                && lvl(leader) < lvl(b) + 0.03
            {
                leader = b;
            }
            let new_leader = before.is_some_and(|b| b != leader) && leader != NONE;
            let importance = if reached.is_empty() && !new_leader { MINOR } else { NOTABLE };
            let place = (leader != NONE).then(|| self.culture_cell(leader)).flatten();
            self.record(EntryKind::Progress { since, inventions, reached, leader, new_leader }, importance, place);
        }
    }

    /// The template text of a century report.
    pub(crate) fn progress_text(&self, since: u64, inventions: u32, reached: &[(Track, u8, u32)], leader: u32, new_leader: bool) -> String {
        let name = |id: u32| self.cultures.get(id as usize).map_or("?", |c| c.name.as_str());
        let mut out = match inventions {
            0 => "A quiet century: nothing new was invented.".to_string(),
            1 => "A century of progress: one new invention.".to_string(),
            n => format!("A century of progress: {n} new inventions."),
        };
        // Techniques used for the first time anywhere in the century (inventions keep their year).
        let end = since + REPORT_EVERY;
        let mut new: Vec<&str> = Vec::new();
        for t in Technique::ALL {
            let first = self.inventions.iter().filter(|i| i.technique == t).map(|i| i.year).min();
            if first.is_some_and(|y| y > since && y <= end) {
                new.push(t.name());
            }
        }
        if !new.is_empty() {
            out.pop();
            // "the first the wheel" reads badly: drop a name's own leading "the".
            // Rust: `strip_prefix` gives Some(rest) when the string starts with it; `unwrap_or(n)` keeps it whole otherwise.
            let new: Vec<&str> = new.iter().map(|n| n.strip_prefix("the ").unwrap_or(n)).collect();
            // One invention can't be "among them".
            let lead = if inventions == 1 { "" } else { "among them " };
            out.push_str(&format!(", {lead}the first {}.", join_and(&new)));
        }
        // Firsts, grouped by people: "The A became the first to farm and to write, and the B…".
        let mut by: Vec<(u32, Vec<&str>)> = Vec::new();
        for &(t, l, c) in reached {
            let phrase = t.phrases()[l as usize];
            // Rust: `iter_mut().find` gives a mutable reference to this people's group, if there is one yet.
            match by.iter_mut().find(|g| g.0 == c) {
                Some(g) => g.1.push(phrase),
                None => by.push((c, vec![phrase])),
            }
        }
        let parts: Vec<String> = by
            .iter()
            .take(3)
            .map(|(c, ps)| {
                let ps: Vec<String> = ps.iter().take(4).map(|p| format!("to {p}")).collect();
                format!("the {} became the first {}", name(*c), join_and(&ps.iter().map(String::as_str).collect::<Vec<_>>()))
            })
            .collect();
        if !parts.is_empty() {
            out.push(' ');
            out.push_str(&capitalise(&parts.join("; ")));
            out.push('.');
        }
        if leader != NONE && new_leader {
            out.push_str(&format!(" The {} are now the most advanced people.", name(leader)));
        } else if leader != NONE && !reached.is_empty() {
            out.push_str(&format!(" The {} remain the most advanced.", name(leader)));
        }
        out
    }
}
