//! Panels and windows for civilisation: the polity, settlement and culture
//! inspector, the chronicle, and the card shown at turning points of history.

use crate::state::{ChronicleFilter, CivSel, Game};
use crate::ui::{approx, thousands};
use bevy_egui::egui::{self, Color32, RichText};
use civ::chronicle::{NOTABLE, TURNING};
use civ::progress::{Track, QUESTIONS};
use civ::{Cap, Civ, Named, NONE};

/// A clickable link inside a panel; clicks are collected and applied after
/// the panel is drawn (the panel borrows the civilisation while drawing).
#[derive(Clone, Copy)]
enum Go {
    Sel(CivSel),
    Cell(u32),
}

// Words for a 0–1 value.
fn degree(v: f32, low: &'static str, mid: &'static str, high: &'static str) -> &'static str {
    if v < 0.35 {
        low
    } else if v < 0.65 {
        mid
    } else {
        high
    }
}

/// Year of history (years since the people came into the world).
fn hist_year(civ: &Civ, year: u64) -> String {
    format!("year {}", thousands(year.saturating_sub(civ.begun) as f64))
}

/// The right-hand panel for the selected polity, settlement or culture.
pub fn civ_panel(ui: &mut egui::Ui, game: &mut Game, now: f64) {
    let (Some(sel), Some(civ)) = (game.civ_sel, game.civ.as_ref()) else { return };
    let mut go: Option<Go> = None;
    let mut rename: Option<String> = None;
    let mut close = false;
    let rename_buf = &mut game.civ_rename;
    egui::Panel::right("civ").resizable(false).default_size(300.0).show(ui, |ui| {
        ui.add_space(6.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Rust: each arm draws one kind of record; a missing id (shouldn't happen) just closes the panel.
            let ok = match sel {
                CivSel::Polity(id) => polity_view(ui, civ, id, &mut go),
                CivSel::Settlement(id) => settlement_view(ui, civ, id, &mut go),
                CivSel::Culture(id) => culture_view(ui, civ, id, &mut go),
            };
            if !ok {
                close = true;
                return;
            }
            ui.separator();
            ui.label("Rename");
            let edit = ui.text_edit_singleline(rename_buf);
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if (ui.button("Apply").clicked() || enter) && !rename_buf.trim().is_empty() {
                    rename = Some(rename_buf.clone());
                }
                if ui.small_button("Close").clicked() {
                    close = true;
                }
            });
        });
    });
    if let (Some(name), Some(c)) = (rename, game.civ.as_mut()) {
        let what = match sel {
            CivSel::Polity(id) => Named::Polity(id),
            CivSel::Settlement(id) => Named::Settlement(id),
            CivSel::Culture(id) => Named::Culture(id),
        };
        c.rename(what, &name);
        game.toast(format!("Renamed to {}", name.trim()), now);
    }
    apply(game, go);
    if close {
        game.civ_sel = None;
    }
}

// Follows a link clicked in a panel or window.
fn apply(game: &mut Game, go: Option<Go>) {
    match go {
        Some(Go::Sel(s)) => game.select_civ(Some(s)),
        Some(Go::Cell(cell)) => {
            if let Some(w) = &game.world {
                let (x, y) = w.grid.xy(cell as usize);
                game.center_on = Some((x as u32, y as u32));
            }
        }
        None => {}
    }
}

// A name that links to a polity, settlement or culture.
fn link(ui: &mut egui::Ui, text: &str, to: CivSel, go: &mut Option<Go>) {
    if ui.link(text).clicked() {
        *go = Some(Go::Sel(to));
    }
}

fn row(ui: &mut egui::Ui, k: &str, v: impl Into<egui::WidgetText>) {
    ui.label(RichText::new(k).weak());
    ui.label(v);
    ui.end_row();
}

// Name, and its meaning if the scribe gave one.
fn title(ui: &mut egui::Ui, name: &str, meaning: &str, custom: bool) {
    ui.add(egui::Label::new(RichText::new(name).heading()).wrap());
    if !meaning.is_empty() {
        ui.label(RichText::new(format!("“{meaning}”")).italics().weak());
    }
    if custom {
        ui.label(RichText::new("Named by you").weak());
    }
}

fn polity_view(ui: &mut egui::Ui, civ: &Civ, id: u32, go: &mut Option<Go>) -> bool {
    let Some(p) = civ.polities.get(id as usize) else { return false };
    title(ui, &p.name, &p.meaning, p.custom_name);
    let culture = &civ.cultures[p.culture as usize];
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(p.rank(civ.peoples_of(id))).color(Color32::from_rgb(p.color[0], p.color[1], p.color[2])).strong());
        ui.label("of the");
        link(ui, &culture.name, CivSel::Culture(p.culture), go);
    });
    if let Some(y) = p.fell {
        ui.colored_label(Color32::from_rgb(220, 150, 120), format!("Fell in {}", hist_year(civ, y)));
    }
    ui.add_space(4.0);
    let area: f32 = (0..life::env::COUNT).filter(|&r| civ.owner[r] == id).map(|r| civ.land.km2[r]).sum();
    egui::Grid::new("polity").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        if let Some(cap) = civ.settlements.get(p.capital as usize) {
            ui.label(RichText::new("Capital").weak());
            link(ui, &cap.name, CivSel::Settlement(cap.id), go);
            ui.end_row();
        }
        if p.alive() {
            row(ui, "People", approx(p.pop));
            row(ui, "Land", format!("{} km²", approx(area as f64)));
            row(ui, "Settlements", p.towns.to_string());
        }
        row(ui, "Founded", hist_year(civ, p.founded));
        if let Some(parent) = p.parent.and_then(|q| civ.polities.get(q as usize)) {
            ui.label(RichText::new("Broke from").weak());
            link(ui, &parent.name, CivSel::Polity(parent.id), go);
            ui.end_row();
        }
    });
    // Wars and trade.
    let wars: Vec<u32> = civ.wars.iter().filter(|w| w.ended.is_none() && (w.a == id || w.b == id)).map(|w| if w.a == id { w.b } else { w.a }).collect();
    if !wars.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(Color32::from_rgb(230, 120, 100), "At war with");
            for q in wars {
                link(ui, &civ.polities[q as usize].name, CivSel::Polity(q), go);
            }
        });
    }
    let partners: Vec<u32> = civ.trade.iter().filter_map(|&(a, b)| if a == id { Some(b) } else if b == id { Some(a) } else { None }).collect();
    if !partners.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Trades with").weak());
            for q in partners {
                link(ui, &civ.polities[q as usize].name, CivSel::Polity(q), go);
            }
        });
    }
    if let Some(cap) = civ.settlements.get(p.capital as usize)
        && ui.button("Centre map here").clicked() {
            *go = Some(Go::Cell(cap.cell));
        }
    // Their towns, biggest first.
    let mut towns: Vec<&civ::Settlement> = civ.living_settlements().filter(|s| civ.owner[s.region as usize] == id).collect();
    towns.sort_by(|a, b| b.pop.total_cmp(&a.pop));
    egui::CollapsingHeader::new(format!("Settlements ({})", towns.len())).default_open(false).show(ui, |ui| {
        for s in towns.iter().take(60) {
            ui.horizontal(|ui| {
                link(ui, &s.name, CivSel::Settlement(s.id), go);
                ui.label(RichText::new(format!("{} · {}", s.kind().label(), approx(s.pop as f64))).weak().small());
            });
        }
    });
    technology(ui, civ, p.culture, go);
    history(ui, civ, |e| civ.entry_involves_polity(e, id), go);
    true
}

fn settlement_view(ui: &mut egui::Ui, civ: &Civ, id: u32, go: &mut Option<Go>) -> bool {
    let Some(s) = civ.settlements.get(id as usize) else { return false };
    title(ui, &s.name, &s.meaning, s.custom_name);
    let capital = civ.is_capital(id);
    ui.label(RichText::new(if capital { format!("{} · capital", s.kind().label()) } else { s.kind().label().to_string() }).strong());
    if let Some(y) = s.abandoned {
        ui.colored_label(Color32::from_rgb(220, 150, 120), format!("Abandoned in {}", hist_year(civ, y)));
    }
    egui::Grid::new("settlement").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        if s.alive() {
            row(ui, "People", approx(s.pop as f64));
        }
        row(ui, "Founded", hist_year(civ, s.founded));
        ui.label(RichText::new("Founded by").weak());
        link(ui, &civ.cultures[s.culture as usize].name, CivSel::Culture(s.culture), go);
        ui.end_row();
        let o = civ.owner[s.region as usize];
        ui.label(RichText::new("Ruled by").weak());
        if o != NONE && s.alive() {
            link(ui, &civ.polities[o as usize].name, CivSel::Polity(o), go);
        } else {
            ui.label("no one");
        }
        ui.end_row();
        let here = civ.culture_of[s.region as usize];
        if here != NONE && here != s.culture {
            ui.label(RichText::new("Now home to").weak());
            link(ui, &civ.cultures[here as usize].name, CivSel::Culture(here), go);
            ui.end_row();
        }
    });
    if ui.button("Centre map here").clicked() {
        *go = Some(Go::Cell(s.cell));
    }
    true
}

fn culture_view(ui: &mut egui::Ui, civ: &Civ, id: u32, go: &mut Option<Go>) -> bool {
    let Some(c) = civ.cultures.get(id as usize) else { return false };
    title(ui, &c.name, &c.meaning, c.custom_name);
    ui.label(RichText::new("A people").strong().color(Color32::from_rgb(c.color[0], c.color[1], c.color[2])));
    if let Some(y) = c.vanished {
        ui.colored_label(Color32::from_rgb(220, 150, 120), format!("Gone since {}", hist_year(civ, y)));
    }
    egui::Grid::new("culture").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        if c.vanished.is_none() {
            row(ui, "People", approx(c.pop));
        }
        row(ui, "Since", hist_year(civ, c.born));
        if let Some(p) = c.parent.and_then(|p| civ.cultures.get(p as usize)) {
            ui.label(RichText::new("Grew from").weak());
            link(ui, &p.name, CivSel::Culture(p.id), go);
            ui.end_row();
        }
        row(ui, "Their tongue", RichText::new(c.language.sample(5).join(", ")).italics());
        row(
            ui,
            "Their ways",
            format!(
                "{}, {}, {}, {}",
                degree(c.mobility, "settled", "roaming at times", "restless"),
                degree(c.cohesion, "quarrelsome", "loyal", "close-knit"),
                degree(c.aggression, "peaceable", "proud", "warlike"),
                degree(c.curiosity, "traditional", "inventive", "endlessly curious")
            ),
        );
        // Each culture's bodies drift toward the climate its people live in (civ::Climate).
        let k = c.climate();
        let moist = if k.moist_opt < 0.25 { "dry" } else if k.moist_opt < 0.55 { "temperate" } else { "wet" };
        let cover = if k.forest < 0.3 { "open country" } else if k.forest < 0.6 { "woodland" } else { "forest" };
        row(ui, "At home in", format!("{moist} {cover}, about {:.0}°C", k.temp_opt));
    });
    let polities: Vec<&civ::Polity> = civ.living_polities().filter(|p| p.culture == id).collect();
    if !polities.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("They rule").weak());
            for p in polities.iter().take(12) {
                link(ui, &p.name, CivSel::Polity(p.id), go);
            }
        });
    }
    if let Some(cell) = civ.culture_cell(id)
        && ui.button("Centre map on their heartland").clicked() {
            *go = Some(Go::Cell(cell));
        }
    ui.add_space(4.0);
    ui.add(egui::Label::new(civ.culture_summary(id)).wrap());
    standings(ui, civ, id);
    technology(ui, civ, id, go);
    // What they call the materials they use.
    egui::CollapsingHeader::new(format!("Their materials ({})", c.names.len())).default_open(false).show(ui, |ui| {
        for (&m, n) in &c.names {
            let what = if n.what.is_empty() { civ.materials.get(m).what.clone() } else { n.what.clone() };
            ui.label(RichText::new(&n.name).strong().italics());
            ui.label(RichText::new(what).small().weak());
        }
    });
    history(ui, civ, |e| civ.entry_involves_culture(e, id), go);
    true
}

// Colour for how far up a track's ladder a rung is (dim → bright gold).
fn rung_color(level: u8, top: u8) -> Color32 {
    let f = level as f32 / top.max(1) as f32;
    // Rust: `as u8` on floats in 0–255 truncates toward zero.
    Color32::from_rgb((150.0 + 100.0 * f) as u8, (150.0 + 60.0 * f) as u8, (160.0 - 80.0 * f) as u8)
}

// Where a culture stands on each progress track, as a ladder with its rung lit.
fn standings(ui: &mut egui::Ui, civ: &Civ, ci: u32) {
    egui::CollapsingHeader::new("Where they stand").id_salt(("stand", ci)).default_open(true).show(ui, |ui| {
        egui::Grid::new(("standgrid", ci)).num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
            for st in civ.standings(ci) {
                let top = st.track.top();
                ui.label(RichText::new(st.track.label()).weak());
                // A short bar for how far up the ladder they are, then the rung's name.
                // Rust: the builder pattern: each method takes the bar by value and hands back a changed copy.
                let bar = egui::ProgressBar::new(st.level as f32 / top as f32).fill(rung_color(st.level, top)).desired_width(50.0).desired_height(8.0);
                ui.add(bar);
                let resp = ui.label(RichText::new(&st.label).color(rung_color(st.level, top)));
                // Hover: every rung of the ladder, theirs marked, and the specifics.
                let ladder: Vec<String> = st
                    .track
                    .rungs()
                    .iter()
                    .enumerate()
                    .map(|(k, r)| if k as u8 == st.level { format!("▶ {r}") } else { format!("   {r}") })
                    .collect();
                let mut tip = ladder.join("\n");
                if !st.detail.is_empty() {
                    tip = format!("{}\n\n{tip}", st.detail);
                }
                resp.on_hover_text(tip);
                ui.end_row();
            }
        });
    });
}

// A culture's inventions (newest first), and what they add up to.
fn technology(ui: &mut egui::Ui, civ: &Civ, ci: u32, go: &mut Option<Go>) {
    let c = &civ.cultures[ci as usize];
    let mut list: Vec<&civ::Invention> = c.know.inventions.iter().map(|&i| &civ.inventions[i as usize]).collect();
    list.sort_by_key(|i| std::cmp::Reverse(i.year));
    egui::CollapsingHeader::new(format!("Technology ({})", list.len())).id_salt(("tech", ci)).default_open(true).show(ui, |ui| {
        for inv in list {
            ui.label(RichText::new(&inv.name).strong());
            ui.label(RichText::new(&inv.description).small());
            ui.horizontal_wrapped(|ui| {
                let when = hist_year(civ, inv.year);
                if inv.culture == ci {
                    ui.label(RichText::new(format!("{} · {when}", inv.technique.name())).weak().small());
                } else {
                    ui.label(RichText::new(format!("{} · learned from the", inv.technique.name())).weak().small());
                    if ui.small_button(civ.cultures[inv.culture as usize].name.as_str()).clicked() {
                        *go = Some(Go::Sel(CivSel::Culture(inv.culture)));
                    }
                }
            });
            ui.add_space(3.0);
        }
    });
    egui::CollapsingHeader::new("What they can do").id_salt(("caps", ci)).default_open(false).show(ui, |ui| {
        egui::Grid::new(("capsgrid", ci)).num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
            for cap in Cap::ALL {
                let v = c.know.caps.get(cap);
                if v <= 0.0 {
                    continue;
                }
                ui.label(RichText::new(cap.label()).weak());
                let text = match cap {
                    Cap::Heat => format!("{v:.0} °C"),
                    Cap::Warmth => format!("+{v:.0} °C of cold"),
                    Cap::Boat => format!("{v:.0} regions of sea"),
                    _ => format!("{v:.2}"),
                };
                let frac = (v / (cap.scale() * 4.0)).clamp(0.0, 1.0);
                ui.add(egui::ProgressBar::new(frac).text(text).desired_width(150.0));
                ui.end_row();
            }
        });
    });
}

// The history entries `test` accepts, newest first.
fn history(ui: &mut egui::Ui, civ: &Civ, test: impl Fn(&civ::Entry) -> bool, go: &mut Option<Go>) {
    egui::CollapsingHeader::new("History").default_open(false).show(ui, |ui| {
        let mut n = 0;
        for e in civ.chronicle.iter().rev().filter(|e| test(e)).take(50) {
            entry_row(ui, civ, e, go);
            n += 1;
        }
        if n == 0 {
            ui.label(RichText::new("Nothing yet.").weak());
        }
    });
}

// One chronicle entry: year, and prose (or the plain text); click to see where.
fn entry_row(ui: &mut egui::Ui, civ: &Civ, e: &civ::Entry, go: &mut Option<Go>) {
    let text = civ.entry_display(e);
    let year = RichText::new(format!("{:>6}", thousands(e.year.saturating_sub(civ.begun) as f64))).monospace().weak();
    ui.horizontal_top(|ui| {
        ui.label(year);
        let body = if e.importance >= TURNING { RichText::new(text).strong() } else { RichText::new(text) };
        let resp = ui.add(egui::Label::new(body).wrap().sense(egui::Sense::click()));
        if let Some(cell) = e.place {
            if resp.clicked() {
                *go = Some(Go::Cell(cell));
            }
            resp.on_hover_text("Click to see where");
        }
    });
}

/// The chronicle window: history, newest first.
pub fn chronicle_window(ctx: &egui::Context, game: &mut Game) {
    if !game.chronicle_open {
        return;
    }
    let Some(civ) = game.civ.as_ref() else { return };
    let mut open = true;
    let mut go: Option<Go> = None;
    let sel = game.civ_sel;
    let scribe = game.scribe.status();
    egui::Window::new("Chronicle").open(&mut open).default_size([440.0, 520.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut game.chronicle_filter, ChronicleFilter::Notable, "Notable");
            ui.selectable_value(&mut game.chronicle_filter, ChronicleFilter::All, "Everything");
            ui.add_enabled_ui(sel.is_some(), |ui| {
                ui.selectable_value(&mut game.chronicle_filter, ChronicleFilter::Selected, "About the selection");
            });
        });
        ui.label(RichText::new("Years count from when your people came into the world. Click an entry to see where it happened.").weak().small());
        ui.separator();
        let filter = game.chronicle_filter;
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 28.0).show(ui, |ui| {
            let mut shown = 0;
            for e in civ.chronicle.iter().rev() {
                let keep = match filter {
                    ChronicleFilter::Notable => e.importance >= NOTABLE,
                    ChronicleFilter::All => true,
                    ChronicleFilter::Selected => match sel {
                        Some(CivSel::Polity(p)) => civ.entry_involves_polity(e, p),
                        Some(CivSel::Culture(c)) => civ.entry_involves_culture(e, c),
                        Some(CivSel::Settlement(s)) => civ.owner_of_settlement(s).is_some_and(|p| civ.entry_involves_polity(e, p)),
                        None => false,
                    },
                };
                if !keep {
                    continue;
                }
                entry_row(ui, civ, e, &mut go);
                shown += 1;
                if shown >= 400 {
                    break;
                }
            }
            if shown == 0 {
                ui.label(RichText::new("Nothing yet.").weak());
            }
        });
        ui.separator();
        // How the scribe is doing.
        let text = match &scribe {
            crate::scribe::Status::Off => "Scribe: resting".to_string(),
            crate::scribe::Status::Starting(m) => format!("Scribe: {m}…"),
            crate::scribe::Status::Ready(m) => format!("Scribe: {m} · {} waiting · {} written", civ.asks_waiting(), game.scribe.answered),
            crate::scribe::Status::Failed(e) => format!("Scribe unavailable ({e}); history keeps its plain names"),
        };
        ui.label(RichText::new(text).weak().small());
    });
    game.chronicle_open = open;
    apply(game, go);
}

/// At a turning point of history, a card says what happened (time is paused).
pub fn event_card(ctx: &egui::Context, game: &mut Game, now: f64) {
    // With auto-pause off, turning points are only toasted.
    if !game.auto_pause {
        while let Some(id) = game.events.pop_front() {
            if let Some(text) = game.civ.as_ref().and_then(|c| c.entry(id).map(|e| c.entry_display(e))) {
                game.toast(text, now);
            }
        }
        game.event_card = None;
        return;
    }
    if game.event_card.is_none() {
        game.event_card = game.events.pop_front();
    }
    let Some(id) = game.event_card else { return };
    let Some(civ) = game.civ.as_ref() else { return };
    let Some(e) = civ.entry(id) else {
        game.event_card = None;
        return;
    };
    let text = civ.entry_display(e);
    let year = hist_year(civ, e.year);
    let place = e.place;
    let (mut cont, mut show, mut chronicle) = (false, false, false);
    egui::Window::new("A turning point")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
        .show(ctx, |ui| {
            ui.set_width(420.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("A TURNING POINT").font(crate::fonts::font(crate::fonts::ROMAN, 15.0)).color(Color32::from_rgb(230, 200, 130)));
                ui.label(RichText::new(year).weak());
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(text).size(16.0)).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                cont = ui.button(RichText::new("Continue").strong()).clicked();
                if place.is_some() {
                    show = ui.button("Show me").clicked();
                }
                chronicle = ui.button("Chronicle").clicked();
                ui.checkbox(&mut game.auto_pause, "Pause at turning points");
            });
        });
    if show && let Some(cell) = place {
        apply(game, Some(Go::Cell(cell)));
    }
    if chronicle {
        game.chronicle_open = true;
    }
    if cont {
        game.event_card = None;
        // Carry on unless another turning point is waiting.
        if game.events.is_empty() {
            game.sim.paused = false;
        }
    }
}

/// The progress window: how advanced the world's peoples are, what they can
/// and can't do yet, the firsts of history, and the century reports.
pub fn progress_window(ctx: &egui::Context, game: &mut Game) {
    if !game.progress_open {
        return;
    }
    let Some(civ) = game.civ.as_ref() else { return };
    let mut open = true;
    let mut go: Option<Go> = None;
    egui::Window::new("Progress").open(&mut open).default_size([560.0, 620.0]).show(ctx, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add(egui::Label::new(civ.world_summary()).wrap());
            ui.add_space(6.0);
            // 1. Yes/no answers.
            ui.label(RichText::new("Can anyone…").strong());
            egui::Grid::new("questions").num_columns(2).spacing([12.0, 3.0]).striped(true).show(ui, |ui| {
                for (q, track, at) in QUESTIONS {
                    ui.label(q);
                    let who = civ.who_can(track, at);
                    ui.horizontal_wrapped(|ui| {
                        if who.is_empty() {
                            ui.label(RichText::new("Not yet").color(Color32::from_rgb(170, 140, 130)));
                        } else {
                            ui.label(RichText::new("✔ Yes:").color(Color32::from_rgb(140, 210, 140)));
                            for &c in who.iter().take(3) {
                                link(ui, &civ.cultures[c as usize].name, CivSel::Culture(c), &mut go);
                            }
                            if who.len() > 3 {
                                ui.label(RichText::new(format!("and {} more", who.len() - 3)).weak());
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            // 2. Every people side by side, most advanced first.
            egui::CollapsingHeader::new("Peoples compared").default_open(true).show(ui, |ui| {
                let mut peoples: Vec<&civ::Culture> = civ.living_cultures().collect();
                peoples.sort_by(|a, b| civ::render::tech_level(civ, b.id).total_cmp(&civ::render::tech_level(civ, a.id)));
                let shown = [Track::Sea, Track::Air, Track::Land, Track::Tools, Track::Food, Track::Knowledge, Track::Power];
                egui::ScrollArea::horizontal().id_salt("compare").show(ui, |ui| {
                    egui::Grid::new("compare").striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
                        ui.label(RichText::new("People").weak());
                        ui.label(RichText::new("Age").weak());
                        for t in shown {
                            ui.label(RichText::new(t.label()).weak());
                        }
                        ui.end_row();
                        for c in peoples.iter().take(30) {
                            link(ui, &c.name, CivSel::Culture(c.id), &mut go);
                            // "the age of engines" → "Engines".
                            let era = civ.era(c.id).trim_start_matches("the age of ");
                            ui.label(capital(era));
                            for t in shown {
                                let l = civ::progress::level(c, t);
                                // Their own route's name where they took a rival one ("Hard ceramics", "Knotted cords"…).
                                let label = civ::progress::route(c, t, l).map_or(t.rungs()[l as usize], |r| r.0);
                                ui.label(RichText::new(label).color(rung_color(l, t.top())).small());
                            }
                            ui.end_row();
                        }
                    });
                });
                if peoples.len() > 30 {
                    ui.label(RichText::new(format!("…and {} more peoples", peoples.len() - 30)).weak().small());
                }
            });
            // 3. The firsts of history.
            egui::CollapsingHeader::new(format!("Firsts ({})", civ.milestones.len())).default_open(true).show(ui, |ui| {
                if civ.milestones.is_empty() {
                    ui.label(RichText::new("Nothing yet.").weak());
                }
                egui::Grid::new("firsts").num_columns(3).spacing([10.0, 2.0]).show(ui, |ui| {
                    for m in civ.milestones.iter().rev() {
                        ui.label(RichText::new(format!("{:>6}", thousands(m.year.saturating_sub(civ.begun) as f64))).monospace().weak());
                        ui.label(format!("{}: {}", m.track.label(), m.track.rungs()[m.level as usize]));
                        link(ui, &civ.cultures[m.culture as usize].name, CivSel::Culture(m.culture), &mut go);
                        ui.end_row();
                    }
                });
            });
            // 4. Century reports, newest first.
            egui::CollapsingHeader::new("Century reports").default_open(true).show(ui, |ui| {
                let mut n = 0;
                for e in civ.chronicle.iter().rev().filter(|e| matches!(e.kind, civ::EntryKind::Progress { .. })) {
                    entry_row(ui, civ, e, &mut go);
                    n += 1;
                }
                if n == 0 {
                    ui.label(RichText::new("The first comes a hundred years after your people arrive.").weak());
                }
            });
        });
    });
    game.progress_open = open;
    apply(game, go);
}

fn capital(s: &str) -> String {
    let mut ch = s.chars();
    // Rust: `chars().next()` takes the first character; `as_str()` is what's left after it.
    ch.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + ch.as_str())
}
