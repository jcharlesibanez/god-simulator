//! Settlements: where people stay put.
//!
//! A region whose people mostly live in one place (farmers, or fishers and
//! foragers who can store food) gets a settlement at its best site: by a big
//! river, on a coast or lake, on good flat land. Each region holds at most
//! one, standing for its chief place. It grows with the region's settled
//! people and with what lets towns get big: surplus food, transport, records,
//! power, crafts, trade, being a capital. How big it can get is capped by
//! how well its people build.

use crate::asks::Ask;
use crate::chronicle::{EntryKind, MINOR, NOTABLE, TURNING};
use crate::land::NO_CELL;
use crate::tech::Cap;
use crate::{Civ, NONE};
use life::env::COUNT;
use serde::{Deserialize, Serialize};
use worldgen::rng::Rng;

/// What kind of place a settlement is, by size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    Village,
    Town,
    City,
    GreatCity,
    Metropolis,
}

impl Kind {
    pub fn of(pop: f32) -> Kind {
        match pop {
            p if p >= 1_000_000.0 => Kind::Metropolis,
            p if p >= 100_000.0 => Kind::GreatCity,
            p if p >= 10_000.0 => Kind::City,
            p if p >= 2_000.0 => Kind::Town,
            _ => Kind::Village,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Village => "Village",
            Kind::Town => "Town",
            Kind::City => "City",
            Kind::GreatCity => "Great city",
            Kind::Metropolis => "Metropolis",
        }
    }

    /// "a city", "a great city"…
    pub fn article(self) -> &'static str {
        match self {
            Kind::Village => "a village",
            Kind::Town => "a town",
            Kind::City => "a city",
            Kind::GreatCity => "a great city",
            Kind::Metropolis => "a metropolis",
        }
    }
}

/// A permanent settlement.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settlement {
    pub id: u32,
    pub name: String,
    pub custom_name: bool,
    pub llm: bool,
    /// What the name means (from the language model).
    #[serde(default)]
    pub meaning: String,
    pub region: u32,
    /// The world cell it stands on.
    pub cell: u32,
    /// The culture that founded it.
    pub culture: u32,
    pub founded: u64,
    pub abandoned: Option<u64>,
    pub pop: f32,
    /// The biggest kind of place it has been.
    pub peak: Kind,
}

impl Settlement {
    pub fn kind(&self) -> Kind {
        Kind::of(self.pop)
    }

    pub fn alive(&self) -> bool {
        self.abandoned.is_none()
    }
}

/// Fewest settled people for a village to form.
const VILLAGE: f32 = 150.0;

impl Civ {
    /// Founds, grows, shrinks and abandons settlements.
    pub(crate) fn update_settlements(&mut self, rng: &mut Rng) {
        for r in 0..COUNT {
            let p = self.pop[r];
            let ci = self.culture_of[r];
            let sid = self.settlement_of[r];
            let f = self.food[r];
            let settled = if ci == NONE { 0.0 } else { p * f.settled };
            if sid == NONE {
                if settled >= VILLAGE && f.settled >= 0.15 && self.land.site[r] != NO_CELL && !self.settlement_near(r) {
                    self.found_settlement(r, ci, rng);
                }
                continue;
            }
            let s = &self.settlements[sid as usize];
            if settled < 30.0 {
                // Emptied out: after a while it is abandoned.
                let s = &mut self.settlements[sid as usize];
                s.pop *= 0.7;
                if s.pop < 20.0 {
                    s.abandoned = Some(self.year);
                    self.settlement_of[r] = NONE;
                    self.record(EntryKind::Abandoned { settlement: sid }, if s_peak_matters(&self.settlements[sid as usize]) { NOTABLE } else { MINOR }, None);
                    self.borders += 1;
                }
                continue;
            }
            let ci = if ci == NONE { s.culture } else { ci };
            let caps = self.cultures[ci as usize].know.caps;
            let capital = self.is_capital(sid);
            let partners = self.trade.iter().filter(|&&(a, b)| self.owner[r] != NONE && (a == self.owner[r] || b == self.owner[r])).count() as f32;
            // How much of the settled people live in the chief place.
            let surplus = f.farm * caps.get(Cap::Crop) * (1.0 + caps.get(Cap::Farm));
            let share = (0.03
                + 0.05 * surplus.min(3.0)
                + 0.06 * caps.get(Cap::Haul)
                + 0.05 * caps.get(Cap::Records)
                + 0.08 * caps.get(Cap::Power)
                + 0.04 * caps.get(Cap::Craft)
                + 0.03 * caps.get(Cap::Prestige)
                + if capital { 0.05 } else { 0.0 }
                + 0.03 * partners.min(4.0))
            .clamp(0.02, 0.6);
            let shelter = caps.get(Cap::Shelter);
            let most = 1000.0 * (1.0 + 2.5 * shelter).powi(2) * if capital { 2.0 } else { 1.0 } * (1.0 + 1.5 * caps.get(Cap::Power));
            // A chief place also draws on the settled people of neighbouring regions that have none of their own.
            let mut hinterland = 0.0;
            for n in crate::settle::ring(r) {
                if self.settlement_of[n] == NONE && self.culture_of[n] != NONE {
                    hinterland += self.pop[n] * self.food[n].settled;
                }
            }
            let target = ((settled + 0.4 * hinterland) * share).min(most).max(30.0);
            let s = &mut self.settlements[sid as usize];
            // Towns grow and shrink gradually.
            s.pop += (target - s.pop) * 0.1;
            let kind = s.kind();
            if kind > s.peak {
                s.peak = kind;
                if kind >= Kind::Town {
                    let first_city = kind >= Kind::City && !self.first_city;
                    if first_city {
                        self.first_city = true;
                    }
                    // A people's first city, a capital becoming a city, and every great city are news; other growth is a footnote.
                    let culture = self.settlements[sid as usize].culture;
                    let culture_first = kind == Kind::City && !self.settlements.iter().any(|x| x.id != sid && x.culture == culture && x.peak >= Kind::City);
                    let importance = if first_city {
                        TURNING
                    } else if kind >= Kind::GreatCity || (kind == Kind::City && (capital || culture_first)) {
                        NOTABLE
                    } else {
                        MINOR
                    };
                    let cell = Some(self.settlements[sid as usize].cell);
                    self.record(EntryKind::Grew { settlement: sid, kind }, importance, cell);
                    // Bigger places deserve a proper name.
                    if !self.settlements[sid as usize].llm {
                        self.ask(Ask::Settlement(sid));
                    }
                }
            }
        }
    }

    fn found_settlement(&mut self, r: usize, ci: u32, rng: &mut Rng) {
        let id = self.settlements.len() as u32;
        let name = {
            let lang = &self.cultures[ci as usize].language;
            let mut rr = Rng::derive(lang.seed, 0x5E7 + id as u64 + rng.below(1000) as u64);
            self.unique_name(|| lang.place(&mut rr))
        };
        self.settlements.push(Settlement {
            id,
            name,
            custom_name: false,
            llm: false,
            meaning: String::new(),
            region: r as u32,
            cell: self.land.site[r],
            culture: ci,
            founded: self.year,
            abandoned: None,
            pop: 60.0,
            peak: Kind::Village,
        });
        self.settlement_of[r] = id;
        self.borders += 1;
        // A culture's first village is a moment; the very first anywhere is a turning point.
        let first_of_culture = !self.settlements.iter().any(|s| s.culture == ci && s.id != id);
        if first_of_culture {
            let importance = if !self.first_village { TURNING } else { NOTABLE };
            self.first_village = true;
            self.record(EntryKind::FirstVillage { settlement: id }, importance, Some(self.land.site[r]));
            self.ask(Ask::Settlement(id));
        }
    }

    /// Whether any of the eight regions around `r` has a living settlement.
    fn settlement_near(&self, r: usize) -> bool {
        ring(r).into_iter().any(|n| self.settlement_of[n] != NONE)
    }

    /// Whether a settlement is some polity's capital.
    pub fn is_capital(&self, sid: u32) -> bool {
        self.living_polities().any(|p| p.capital == sid)
    }

    /// A name not already used by another settlement or polity (tries a few times).
    // Rust: `mut make: impl FnMut() -> String` takes a closure that produces candidate names.
    pub(crate) fn unique_name(&self, mut make: impl FnMut() -> String) -> String {
        let mut name = make();
        for _ in 0..8 {
            let taken = self.settlements.iter().any(|s| s.name == name) || self.polities.iter().any(|p| p.name == name);
            if !taken {
                break;
            }
            name = make();
        }
        name
    }

    /// The living settlements.
    pub fn living_settlements(&self) -> impl Iterator<Item = &Settlement> + '_ {
        self.settlements.iter().filter(|s| s.alive())
    }
}

// Whether a settlement was ever big enough that its end is news.
fn s_peak_matters(s: &Settlement) -> bool {
    s.peak >= Kind::City
}

/// The (up to) eight regions around `r`.
pub fn ring(r: usize) -> Vec<usize> {
    let (rx, ry) = life::env::rxy(r);
    let mut out = Vec::with_capacity(8);
    // Rust: nested loops over -1..=1 visit the 3×3 block; the centre and rows off the poles are skipped.
    for dy in -1i32..=1 {
        let y = ry as i32 + dy;
        if y < 0 || y >= life::env::RH as i32 {
            continue;
        }
        for dx in -1isize..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            out.push(life::env::ridx(rx as isize + dx, y as usize));
        }
    }
    out
}
