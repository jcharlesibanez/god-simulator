//! Panels and dialogs.

use crate::saves;
// Rust: `crate::state` is a sibling module in this binary crate; this imports a type, an enum and a function from it.
use crate::herds;
use crate::state::{Game, SPEEDS, Tool, random_seed};
use bevy_egui::egui::{self, Color32, RichText};
use life::render::Overlay;
use life::{Diet, Species};
use worldgen::render::MapMode;
use worldgen::{FeatureKind, WorldSize};

// Top toolbar: menus, map-mode toggle, tool picker, brush settings, help.
pub fn top_bar(ui: &mut egui::Ui, game: &mut Game) {
    // Rust: egui passes a child `ui` into each closure; the inner parameter shadows the outer one, so the same name refers to the nested area.
    egui::Panel::top("top_bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("God Simulator").font(crate::fonts::font(crate::fonts::ROMAN, 14.0)));
            ui.separator();
            // Rust: immediate mode in practice: button() draws the button and returns a Response, and .clicked() says whether it was clicked this frame.
            if ui.button("New world…").clicked() {
                game.new_world.open = true;
            }
            let has_world = game.world.is_some();
            if ui.button("Save/Load…").clicked() {
                game.files.open = true;
            }
            // Atlas only makes sense once a world exists.
            if ui.add_enabled(has_world, egui::Button::new("Atlas")).clicked() {
                game.atlas_open = !game.atlas_open;
            }
            if ui.add_enabled(game.life.is_some(), egui::Button::new("Bestiary (B)")).clicked() {
                game.bestiary_open = !game.bestiary_open;
            }
            if ui
                .add_enabled(game.civ.is_some(), egui::Button::new("📜 Chronicle (H)"))
                .on_hover_text("The history of your people's civilisations")
                .clicked()
            {
                game.chronicle_open = !game.chronicle_open;
            }
            if ui
                .add_enabled(game.civ.is_some(), egui::Button::new("📈 Progress (G)"))
                .on_hover_text("How advanced civilisation is: what your people can and can't do yet")
                .clicked()
            {
                game.progress_open = !game.progress_open;
            }
            // Your People: design them, or (once they live) show them.
            let has_people = game.life.as_ref().is_some_and(|b| b.people().is_some());
            let people_label = "✏ People (P)";
            if ui
                .add_enabled(game.life.is_some(), egui::Button::new(people_label))
                .on_hover_text(if has_people { "Show your people" } else { "Draw an intelligent species and place it in the world" })
                .clicked()
            {
                crate::designer::open(game);
            }
            ui.separator();

            // Rust: passing `&mut game.mode` lets the widget write the new value directly into our state when clicked.
            ui.selectable_value(&mut game.mode, MapMode::Terrain, "Terrain (1)");
            ui.selectable_value(&mut game.mode, MapMode::Political, "Political (2)");
            // Overlay picker: life overlays, and civilisation map modes once there is a civilisation.
            let current = match game.civ_overlay {
                Some(c) => c.label(),
                None => game.overlay.label().to_string(),
            };
            egui::ComboBox::from_id_salt("overlay")
                .selected_text(format!("{current} (L)"))
                .show_ui(ui, |ui| {
                    for o in Overlay::ALL {
                        // Rust: `selectable_label(selected, text)` returns a Response; clicking it picks this overlay.
                        if ui.selectable_label(game.civ_overlay.is_none() && game.overlay == o, o.label()).clicked() {
                            game.overlay = o;
                            game.civ_overlay = None;
                        }
                    }
                    if let Some(c) = &game.civ {
                        ui.separator();
                        use civ::render::CivOverlay;
                        for o in [CivOverlay::Technology, CivOverlay::Cultures, CivOverlay::Population] {
                            if ui.selectable_label(game.civ_overlay == Some(o), o.label()).clicked() {
                                game.civ_overlay = Some(o);
                                game.overlay = Overlay::Off;
                            }
                        }
                        // Where a technique is known (only techniques someone has found).
                        ui.menu_button("Who knows…", |ui| {
                            for t in civ::Technique::ALL {
                                if c.firsts & t.bit() == 0 {
                                    continue;
                                }
                                let o = CivOverlay::Knows(t);
                                if ui.selectable_label(game.civ_overlay == Some(o), t.name()).clicked() {
                                    game.civ_overlay = Some(o);
                                    game.overlay = Overlay::Off;
                                    ui.close();
                                }
                            }
                        });
                    }
                });
            ui.separator();

            ui.selectable_value(&mut game.tool, Tool::Select, "Select (Q)");
            // Once the people have settled, the land is theirs and can't be reshaped.
            let settled = game.world_settled();
            if settled {
                ui.label(RichText::new("🔒").weak())
                    .on_hover_text("The land is settled: once your people build villages, the world is theirs. You can only watch (and name things).");
                if matches!(game.tool, Tool::Raise | Tool::Lower) {
                    game.tool = Tool::Select;
                }
            } else {
                ui.selectable_value(&mut game.tool, Tool::Raise, "Raise (E)").on_hover_text("Raise land");
                ui.selectable_value(&mut game.tool, Tool::Lower, "Lower (R)").on_hover_text("Lower land");
            }
            ui.selectable_value(&mut game.tool, Tool::Smite, "⚡ Smite (T)")
                .on_hover_text("Strike down animals under the brush");
            // Brush settings only appear for the brush tools; strength uses a log slider for its wide range.
            if game.tool != Tool::Select {
                ui.add(egui::Slider::new(&mut game.brush_radius, 1.0..=40.0).text("radius"));
            }
            if matches!(game.tool, Tool::Raise | Tool::Lower) {
                ui.add(
                    egui::Slider::new(&mut game.brush_strength, 100.0..=6000.0)
                        .logarithmic(true)
                        .text("m/s"),
                );
            }
            if game.tool == Tool::Smite {
                // Rust: add_enabled greys the checkbox out when no species is selected.
                ui.add_enabled(
                    game.species_sel.is_some(),
                    egui::Checkbox::new(&mut game.smite_selected_only, "only the selected species"),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Help button pinned to the right edge; time controls next to it (right-to-left order).
                if ui.button("?").on_hover_text("Controls").clicked() {
                    game.help_open = !game.help_open;
                }
                ui.separator();
                time_controls(ui, game);
                if game.civ.is_some() {
                    ui.checkbox(&mut game.auto_pause, "").on_hover_text("Pause at turning points of history");
                }
            });
        });
    });
}

// Bottom bar: details about the hovered cell, plus seed and map size.
// Rust: takes &Game (read-only), because the status bar only displays things.
pub fn status_bar(ui: &mut egui::Ui, game: &Game) {
    egui::Panel::bottom("status").show(ui, |ui| {
        ui.horizontal(|ui| {
            // Rust: let-else with a reference: w becomes &World.
            let Some(w) = &game.world else {
                ui.label("No world yet");
                return;
            };
            if let Some(i) = game.hover {
                let g = w.grid;
                let (x, y) = g.xy(i);
                let lat = g.lat_deg(y);
                // Coordinates as e.g. "12.3°N 45.6°W".
                let lon = g.lon(x).to_degrees();
                // Rust: format! with {:.1} rounds to one decimal; the `if` expressions inside choose N/S and E/W.
                ui.label(format!(
                    "{:.1}°{} {:.1}°{}",
                    lat.abs(),
                    if lat >= 0.0 { "N" } else { "S" },
                    lon.abs(),
                    if lon >= 0.0 { "E" } else { "W" }
                ));
                ui.separator();
                let e = w.elevation[i];
                // Lake depth is surface minus floor; sea depth is just negative elevation.
                if w.lake[i] {
                    ui.label(format!("Lake, depth {:.0} m", w.surface[i] - e));
                } else if e <= 0.0 {
                    ui.label(format!("Depth {:.0} m", -e));
                } else {
                    ui.label(format!("Elevation {:.0} m", e));
                }
                ui.separator();
                ui.label(format!("{:.1} °C", w.temperature[i]));
                ui.separator();
                ui.label(w.biome[i].name());
                if w.is_river(i) {
                    ui.label("· river");
                }
                // Life in the hovered region: how lush, how many species, and the most common.
                if let Some(b) = game.life.as_ref().filter(|b| b.env.is_ready() && !w.is_water(i)) {
                    let (x, y) = w.grid.xy(i);
                    let r = b.env.region_of(x, y);
                    let top = b.top_at(r, 1);
                    let count = b.living().filter(|s| b.present(s, r)).count();
                    ui.separator();
                    let lush = if b.env.capacity[r] > 0.0 { b.plants[r] / b.env.capacity[r] * 100.0 } else { 0.0 };
                    ui.label(format!("🌿 {lush:.0}%"));
                    ui.label(format!("· {count} species"));
                    // Rust: `top.first()` is an Option<&(u32, f32)>; the pattern `Some(&(id, _))` copies the id out.
                    if let Some(&(id, _)) = top.first() {
                        ui.label(RichText::new(format!("· mostly {}", b.species[id as usize].name)).weak());
                    }
                }
                // Who lives and rules here.
                if let Some(c) = game.civ.as_ref().filter(|c| c.is_ready() && !w.is_water(i)) {
                    let (x, y) = w.grid.xy(i);
                    let r = c.land.cell;
                    let r = life::env::ridx((x / r) as isize, y / r);
                    let o = c.owner[r];
                    let cu = c.culture_of[r];
                    if o != civ::NONE || cu != civ::NONE {
                        ui.separator();
                    }
                    if o != civ::NONE {
                        ui.label(RichText::new(&c.polities[o as usize].name).strong());
                    }
                    if cu != civ::NONE {
                        ui.label(RichText::new(format!("· the {} ({})", c.cultures[cu as usize].name, approx(c.pop[r] as f64))).weak());
                    }
                }
                ui.separator();
                // Name and kind of the feature under the cursor.
                if let Some(f) = w.feature_at(i) {
                    ui.label(RichText::new(&f.name).strong());
                    ui.label(format!("({})", f.kind.label().to_lowercase()));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "seed {} · {}×{}",
                        w.params.seed, w.grid.width, w.grid.height
                    ))
                    .weak(),
                );
            });
        });
    });
}

/// Right-hand panel for the selected feature (info + rename) or species.
pub fn selection_panel(ui: &mut egui::Ui, game: &mut Game, now: f64) {
    if game.species_sel.is_some() {
        species_panel(ui, game, now);
        return;
    }
    if game.civ_sel.is_some() {
        crate::civ_ui::civ_panel(ui, game, now);
        return;
    }
    // Rust: both must be Some, otherwise return; as_ref borrows the world instead of moving it.
    let (Some(sel), Some(world)) = (game.selection, game.world.as_ref()) else {
        return;
    };
    // Selection may point at a feature that no longer exists after a recompute.
    // Rust: .cloned() copies the Feature out, so we no longer borrow `world` and can modify `game` freely below.
    let Some(f) = world.features.get(sel as usize).cloned() else {
        game.selection = None;
        return;
    };
    // Renaming is disabled mid-recompute, because the result would overwrite the new name.
    let busy = game.recompute_job.is_some() || game.derived_dirty;
    // Actions are collected here and applied after the panel closure, to avoid borrowing `game` twice.
    let mut rename: Option<String> = None;
    let mut close = false;
    // Rust: the closure below borrows game.rename_buf mutably. That's allowed because the other captures (f, busy, rename, close) are separate variables.
    egui::Panel::right("selection").resizable(false).default_size(260.0).show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading(&f.name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.label(RichText::new(f.kind.label()).color(kind_color(f.kind)));
        ui.add_space(4.0);
        ui.label(format!("Area: {} km²", thousands(f.area_km2)));
        if f.custom_name {
            ui.label(RichText::new("Named by you").weak());
        }
        ui.separator();
        ui.label("Rename");
        // Rust: `&mut game.rename_buf` lets the text box edit the String in place.
        let edit = ui.add_enabled(
            !busy,
            egui::TextEdit::singleline(&mut game.rename_buf).hint_text("New name"),
        );
        // Pressing Enter in the text box also applies.
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let apply = ui.add_enabled(!busy, egui::Button::new("Apply")).clicked();
            if (apply || enter) && !game.rename_buf.trim().is_empty() {
                rename = Some(game.rename_buf.clone());
            }
            // Revert restores the current name in the box.
            if ui.button("Revert").clicked() {
                game.rename_buf = f.name.clone();
            }
        });
        if busy {
            ui.label(RichText::new("Wait for the map to finish updating…").weak());
        }
        ui.add_space(8.0);
        if ui.button("Centre map here").clicked() {
            game.center_on = Some(f.anchor);
        }
    });
    // Rust: apply the deferred action now that the panel closure (and its borrows) have ended.
    if let Some(name) = rename {
        if let Some(w) = game.world.as_mut() {
            w.rename(sel, name.trim());
        }
        game.toast(format!("Renamed to {}", name.trim()), now);
    }
    if close {
        game.selection = None;
    }
}

// Atlas: a filterable list of every named feature, grouped by kind.
pub fn atlas_window(ctx: &egui::Context, game: &mut Game) {
    if !game.atlas_open {
        return;
    }
    // Rust: let-else on a single line; `return` with no value, since the function returns ().
    let Some(world) = game.world.as_ref() else { return };
    let mut open = game.atlas_open;
    let mut pick: Option<u32> = None;
    egui::Window::new("Atlas")
        .open(&mut open)
        .default_size([300.0, 420.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Filter");
                ui.text_edit_singleline(&mut game.atlas_filter);
            });
            ui.separator();
            // Case-insensitive search.
            let filter = game.atlas_filter.to_lowercase();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for kind in [
                    FeatureKind::Continent,
                    FeatureKind::Ocean,
                    FeatureKind::Sea,
                    FeatureKind::Island,
                    FeatureKind::Lake,
                ] {
                    // Features of this kind, skipping specks under 4 cells, matching the filter, biggest first.
                    // Rust: two filter() calls chained; collect into Vec<_>, a Vec of &Feature with the element type inferred.
                    let mut items: Vec<_> = world
                        .features
                        .iter()
                        .filter(|f| f.kind == kind && f.cells >= 4)
                        .filter(|f| filter.is_empty() || f.name.to_lowercase().contains(&filter))
                        .collect();
                    if items.is_empty() {
                        continue;
                    }
                    // Rust: sort_by_key sorts by a key; Reverse makes it descending (biggest first).
                    items.sort_by_key(|f| std::cmp::Reverse(f.cells));
                    // One collapsible section per kind; continents and oceans start expanded.
                    egui::CollapsingHeader::new(format!("{}s ({})", kind.label(), items.len()))
                        // Rust: matches! again, as a compact "is it one of these variants" test.
                        .default_open(matches!(kind, FeatureKind::Continent | FeatureKind::Ocean))
                        .show(ui, |ui| {
                            for f in items {
                                let sel = game.selection == Some(f.id);
                                if ui
                                    .selectable_label(sel, &f.name)
                                    .on_hover_text(format!("{} km²", thousands(f.area_km2)))
                                    .clicked()
                                {
                                    pick = Some(f.id);
                                }
                            }
                        });
                }
            });
        });
    game.atlas_open = open;
    // Clicking an entry selects it and centres the map on it.
    if let Some(id) = pick {
        // Rust: (u32, u32) is Copy, so `anchor` is a copy and the borrow of game.world ends right here, before game.select() needs &mut game.
        let anchor = game.world.as_ref().unwrap().features[id as usize].anchor;
        game.select(Some(id));
        game.center_on = Some(anchor);
    }
}

// Dialog for choosing generation parameters.
pub fn new_world_dialog(ctx: &egui::Context, game: &mut Game) {
    if !game.new_world.open {
        return;
    }
    let mut open = true;
    let mut go = false;
    // Rust: a short alias: d is &mut NewWorldDialog, borrowing that one field of game.
    let d = &mut game.new_world;
    egui::Window::new("New world")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::Grid::new("params").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Seed");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.seed_text).desired_width(120.0));
                    if ui.button("🎲").on_hover_text("Random seed").clicked() {
                        d.seed_text = random_seed().to_string();
                    }
                });
                ui.end_row();

                ui.label("Size");
                egui::ComboBox::from_id_salt("size")
                    .selected_text(d.params.size.label())
                    .show_ui(ui, |ui| {
                        for s in WorldSize::ALL {
                            ui.selectable_value(&mut d.params.size, s, s.label());
                        }
                    });
                ui.end_row();

                ui.label("Ocean coverage");
                // Show ocean coverage as a percentage.
                let mut pct = d.params.ocean_fraction * 100.0;
                ui.add(egui::Slider::new(&mut pct, 10.0..=95.0).suffix(" %"));
                d.params.ocean_fraction = pct / 100.0;
                ui.end_row();

                ui.label("Tectonic plates");
                // Rust: the slider's range `4..=40` is an inclusive range value.
                ui.add(egui::Slider::new(&mut d.params.plates, 4..=40));
                ui.end_row();

                ui.label("Continental plates");
                // Can't have more continental plates than plates.
                let max = d.params.plates;
                ui.add(egui::Slider::new(&mut d.params.continents, 1..=max));
                ui.end_row();

                ui.label("Climate");
                ui.add(
                    egui::Slider::new(&mut d.params.temperature_offset, -15.0..=10.0)
                        .suffix(" °C")
                        .text("vs Earth-like"),
                );
                ui.end_row();
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Generate").strong()).clicked() {
                    go = true;
                }
                if ui.button("Reset to defaults").clicked() {
                    // Reset everything except the seed.
                    let seed = d.params.seed;
                    // Rust: struct update syntax: keep the seed and reset every other field to its default.
                    d.params = worldgen::WorldParams { seed, ..Default::default() };
                }
            });
        });
    if go {
        // Accept numbers directly; hash anything else so words work as seeds.
        // Rust: parse::<u64>() uses turbofish to say which type to parse into. On Err, the closure runs instead, receiving the error (ignored with _).
        let seed = d.seed_text.trim().parse::<u64>().unwrap_or_else(|_| {
            // Rust: fold() threads an accumulator through every item: start from the FNV offset and mix in each byte.
            d.seed_text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            })
        });
        d.params.seed = seed;
        // The plate slider may have dropped below the continent count; fix it before generating.
        d.params.continents = d.params.continents.min(d.params.plates);
        let params = d.params.clone();
        // Rust: we can use `game` directly again — `d`'s borrow ended at its last use above (non-lexical lifetimes).
        game.new_world.open = false;
        game.start_generation(params);
    } else {
        game.new_world.open = open;
    }
}

// Save/Load dialog.
pub fn files_dialog(ctx: &egui::Context, game: &mut Game, now: f64) {
    if !game.files.open {
        return;
    }
    let mut open = true;
    // Actions to run after the window closure.
    // Rust: a full path like std::path::PathBuf works without a `use` statement.
    let mut save_to: Option<std::path::PathBuf> = None;
    let mut load_from: Option<std::path::PathBuf> = None;
    egui::Window::new("Save / Load")
        .open(&mut open)
        .collapsible(false)
        .default_size([380.0, 360.0])
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            if game.world.is_some() {
                ui.heading("Save");
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut game.files.save_name);
                    if ui.button("Save").clicked() {
                        let path = saves::path_for(&game.files.save_name);
                        // Overwriting needs a second click on Save with the same name.
                        if path.exists()
                            // Rust: as_deref() turns Option<String> into Option<&str>; &*string turns a String into &str, so the two Options can be compared.
                            && game.files.confirm_overwrite.as_deref() != Some(&*game.files.save_name)
                        {
                            game.files.confirm_overwrite = Some(game.files.save_name.clone());
                        } else {
                            save_to = Some(path);
                        }
                    }
                });
                // Rust: `*name == ...` dereferences the &String to compare it with the other String.
                // Rust: a "let chain": `if let PATTERN = x && cond && let ...` runs the block only when every pattern matches and every condition holds (one `if` instead of nested ones).
                if let Some(name) = &game.files.confirm_overwrite
                    && *name == game.files.save_name {
                        ui.colored_label(
                            Color32::from_rgb(255, 200, 90),
                            "A save with this name exists. Click Save again to overwrite.",
                        );
                    }
                ui.separator();
            }
            ui.heading("Load");
            // Existing saves, newest first.
            let list = saves::list();
            if list.is_empty() {
                ui.label(RichText::new("No saves yet.").weak());
            }
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                // Rust: `for s in list` consumes the Vec, so each s is an owned SaveEntry.
                for s in list {
                    ui.horizontal(|ui| {
                        if ui.button("Load").clicked() {
                            load_from = Some(s.path.clone());
                        }
                        ui.label(RichText::new(&s.name).strong());
                        ui.label(
                            RichText::new(format!(
                                "{} · {:.1} MB",
                                saves::ago(s.modified),
                                s.size as f64 / 1e6
                            ))
                            .weak(),
                        );
                    });
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Folder: {}", saves::save_dir().display())).weak().small());
        });
    game.files.open = open;

    if let Some(path) = save_to {
        // Don't save half-updated data.
        if game.busy() {
            game.toast("Wait for the map to finish updating, then save.", now);
        } else if let Some(w) = &game.world {
            // Rust: match on Result<(), SaveError>: Ok(()) matches success with no value. as_ref() lends the biosphere without moving it.
            match civ::save::save_file(&path, w, game.life.as_ref(), game.civ.as_ref()) {
                Ok(()) => {
                    // Rust: file_stem() is an Option (None for paths like ".."); unwrap() is safe since we built this path from a name.
                    game.toast(format!("Saved {}", path.file_stem().unwrap().to_string_lossy()), now);
                    game.files.confirm_overwrite = None;
                    game.files.open = false;
                }
                Err(e) => game.toast(format!("Save failed: {e}"), now),
            }
        }
    }
    // Load replaces the current world.
    if let Some(path) = load_from {
        match civ::save::load_file(&path) {
            Ok(civ::save::Planet { world, life, civ }) => {
                game.set_world(world, life, civ);
                game.files.save_name = path.file_stem().unwrap().to_string_lossy().into_owned();
                game.files.open = false;
                game.toast("World loaded", now);
            }
            Err(e) => game.toast(format!("Load failed: {e}"), now),
        }
    }
}

// Centred progress bar while a world generates.
pub fn progress_overlay(ctx: &egui::Context, game: &Game) {
    // Rust: matching a tuple of two Option references; the world job wins if both are running, and with neither we return early.
    let (title, job) = match (&game.gen_job, &game.life_job) {
        (Some(j), _) => ("Creating world", j.progress()),
        (None, Some(j)) => ("Bringing forth life", j.progress()),
        (None, None) => return,
    };
    // Latest stage and fraction from the worker; the window repaints continuously below.
    let (stage, frac) = job;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(320.0);
            ui.vertical_centered(|ui| {
                ui.heading(title);
                ui.add_space(6.0);
                ui.add(egui::ProgressBar::new(frac).animate(true));
                ui.label(format!("{stage}…"));
            });
        });
    ctx.request_repaint();
}

// Controls reference.
pub fn help_window(ctx: &egui::Context, game: &mut Game) {
    let mut open = game.help_open;
    egui::Window::new("Controls").open(&mut open).resizable(false).show(ctx, |ui| {
        egui::Grid::new("help").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            // Rust: an array of (&str, &str) tuples, destructured as we loop.
            for (k, v) in [
                ("Scroll", "Zoom"),
                ("Right/middle drag", "Pan (left drag too, in Select)"),
                ("WASD / arrows", "Pan"),
                ("1 / 2", "Terrain / political map"),
                ("Q / E / R / T", "Select / raise land / lower land / smite"),
                ("Click", "Select an ocean, sea, lake, landmass or herd"),
                ("Space", "Pause / resume time"),
                ("L", "Cycle life overlay"),
                ("B", "Bestiary (all species)"),
                ("P", "Your People: draw them, or show them"),
                ("H", "The chronicle of their history"),
                ("G", "Progress: how advanced civilisation is"),
                ("Click (political map)", "Select a polity; click a town to select it"),
                ("Ctrl+Z", "Undo a stroke while drawing"),
                ("Esc", "Clear selection"),
            ] {
                ui.label(RichText::new(k).strong());
                ui.label(v);
                ui.end_row();
            }
        });
    });
    game.help_open = open;
}

pub fn toast(ctx: &egui::Context, game: &mut Game, now: f64) {
    // Rust: msg is &String and t is &f64 here; `now - t` works because arithmetic is implemented for references to numbers too.
    if let Some((msg, t)) = &game.toast {
        // Toasts disappear after 3 seconds.
        if now - t > 3.0 {
            game.toast = None;
            return;
        }
        egui::Area::new("toast".into())
            .anchor(egui::Align2::CENTER_TOP, [0.0, 48.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // Rust: as_str() borrows the String as a &str.
                    ui.label(msg.as_str());
                });
            });
        ctx.request_repaint();
    }
}

// Global keyboard shortcuts (ignored while typing in a text field).
pub fn shortcuts(ctx: &egui::Context, game: &mut Game) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    // Rust: this closure mutates `game` (captured &mut) based on the input state.
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Num1) {
            game.mode = MapMode::Terrain;
        }
        if i.key_pressed(egui::Key::Num2) {
            game.mode = MapMode::Political;
        }
        if i.key_pressed(egui::Key::Q) {
            game.tool = Tool::Select;
        }
        // Rust: `game.world_settled()` borrows game only for the call, so it can sit inside the input closure.
        let settled = game.world_settled();
        if i.key_pressed(egui::Key::E) && !settled {
            game.tool = Tool::Raise;
        }
        if i.key_pressed(egui::Key::R) && !settled {
            game.tool = Tool::Lower;
        }
        if i.key_pressed(egui::Key::H) && game.civ.is_some() {
            game.chronicle_open = !game.chronicle_open;
        }
        if i.key_pressed(egui::Key::G) && game.civ.is_some() {
            game.progress_open = !game.progress_open;
        }
        if i.key_pressed(egui::Key::T) {
            game.tool = Tool::Smite;
        }
        if i.key_pressed(egui::Key::Space) {
            game.sim.paused = !game.sim.paused;
        }
        if i.key_pressed(egui::Key::L) {
            game.overlay = if game.civ_overlay.is_some() { Overlay::Vegetation } else { game.overlay.next() };
            game.civ_overlay = None;
        }
        if i.key_pressed(egui::Key::B) && game.life.is_some() {
            game.bestiary_open = !game.bestiary_open;
        }
        if i.key_pressed(egui::Key::P) && game.life.is_some() {
            crate::designer::open(game);
        }
        if i.key_pressed(egui::Key::Escape) {
            game.selection = None;
            game.species_sel = None;
            game.civ_sel = None;
        }
    });
}

// Blue for water features, sand for land.
fn kind_color(k: FeatureKind) -> Color32 {
    if k.is_water() {
        Color32::from_rgb(120, 170, 230)
    } else {
        Color32::from_rgb(200, 180, 120)
    }
}

// Format a number with thousands separators, e.g. 1234567 → "1,234,567".
// Rust: chars().enumerate() walks the characters with their index; push(',') and push(c) append one char to the String.
pub(crate) fn thousands(v: f64) -> String {
    let s = format!("{:.0}", v);
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        // Insert a comma before every group of three digits from the right.
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// Pause/play, speed buttons and the year, laid out right-to-left inside the top bar.
fn time_controls(ui: &mut egui::Ui, game: &mut Game) {
    let Some(b) = &game.life else {
        ui.label(RichText::new("No life yet").weak());
        return;
    };
    // Rust: the year is copied out first, so the immutable borrow `b` ends before game.sim is changed below.
    let year = b.year;
    let measured = game.sim.measured;
    // Show the real rate when the CPU can't keep up with the chosen speed.
    let wanted = SPEEDS[game.sim.speed];
    let slow = !game.sim.paused && measured > 0.0 && measured < wanted * 0.8;
    let year_text = RichText::new(format!("Year {}", thousands(year as f64))).strong().monospace();
    ui.label(year_text).on_hover_text(if slow {
        format!("Running at {measured:.0} years/s (the simulation can't go faster on this machine)")
    } else {
        "Years since your world's history began".to_string()
    });
    // Speed buttons, fastest first because the layout runs right to left.
    for (i, s) in SPEEDS.iter().enumerate().rev() {
        let label = format!("{s:.0}×");
        if ui.selectable_label(!game.sim.paused && game.sim.speed == i, label).on_hover_text(format!("{s:.0} years per second")).clicked() {
            game.sim.speed = i;
            game.sim.paused = false;
        }
    }
    let icon = if game.sim.paused { "▶" } else { "⏸" };
    if ui.button(icon).on_hover_text("Pause / resume (Space)").clicked() {
        game.sim.paused = !game.sim.paused;
    }
}

// Words for traits, for the species panel.
fn mass_text(kg: f32) -> String {
    if kg < 1.0 {
        format!("{:.0} g", kg * 1000.0)
    } else if kg < 1000.0 {
        format!("{kg:.1} kg")
    } else {
        format!("{:.1} t", kg / 1000.0)
    }
}

/// "3.4 million", "52,000", "870".
pub(crate) fn approx(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.1} billion", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} million", n / 1e6)
    } else if n >= 1e4 {
        // Round to the nearest thousand.
        thousands((n / 1000.0).round() * 1000.0)
    } else {
        thousands(n)
    }
}

/// "Large herbivore · flies" style one-line description.
fn describe(s: &Species) -> String {
    let t = &s.traits;
    let moves = if t.flight { "flies" } else { "walks" };
    format!("{} {} · {}", t.size_label(), t.diet().label().to_lowercase(), moves)
}

// Little swatch-and-icon picture of a species.
fn portrait(ui: &mut egui::Ui, s: &Species, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, Color32::from_rgb(54, 70, 52));
    let t = &s.traits;
    let col = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
    let dark = Color32::from_rgb(t.color[0] / 3, t.color[1] / 3, t.color[2] / 3);
    let at = rect.center();
    let s_px = rect.height() * 0.7;
    if t.flight {
        herds::bird(&p, at, s_px, col, dark, 0.6);
    } else {
        herds::animal(&p, at, s_px, 1.0, col, dark, 0.6, t);
    }
}

/// Side panel for the selected species: description, traits, lineage, rename and smite.
fn species_panel(ui: &mut egui::Ui, game: &mut Game, now: f64) {
    // Rust: a let-else chain: return unless a species is selected and life exists.
    let (Some(id), Some(b)) = (game.species_sel, game.life.as_ref()) else { return };
    let Some(s) = b.species.get(id as usize) else {
        game.species_sel = None;
        return;
    };
    // Actions to apply after the panel closure (it holds borrows of `b`).
    let mut rename: Option<String> = None;
    let mut pick: Option<u32> = None;
    let mut centre: Option<(u32, u32)> = None;
    let mut show_range = false;
    let mut close = false;
    let mut ask_exterminate = false;
    let mut spare = false;
    let mut exterminate = false;
    let confirming = game.confirm_exterminate == Some(id);
    let art = game.people_art.as_ref();
    let civ = game.civ.as_ref();
    // Once the people have settled, they're beyond the player's power.
    let untouchable = s.is_people() && civ.is_some_and(|c| c.settled());
    let mut open_cultures = false;
    // Rust: `&mut game.species_rename` is a mutable borrow of one field, while `b` borrows game.life; separate fields, so both are allowed at once.
    let rename_buf = &mut game.species_rename;
    egui::Panel::right("species").resizable(false).default_size(280.0).show(ui, |ui| {
        ui.add_space(6.0);
        // The name gets its own line and wraps if long (Roman capitals are wide).
        // Rust: Label::new(...).wrap() builds a label widget that breaks onto several lines instead of overflowing.
        ui.add(egui::Label::new(RichText::new(&s.name).heading()).wrap());
        ui.horizontal(|ui| {
            ui.label(RichText::new(s.scientific()).italics().weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    close = true;
                }
            });
        });
        // The player's people get their painted portrait, their description and homelands.
        // Rust: `as_deref()` turns &Option<Box<People>> into Option<&People>.
        if let (Some(rec), Some(art)) = (s.people.as_deref(), art.filter(|a| a.id == s.id)) {
            ui.add_space(4.0);
            let side = ui.available_width().min(256.0);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
            ui.painter().image(art.portrait.id(), rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
            resp.on_hover_text(if rec.painted { "Painted by the AI from your sketch" } else { "Your sketch" });
            if !rec.description.is_empty() {
                ui.label(RichText::new(&rec.description).italics());
            }
            ui.label(RichText::new(format!("First settled in {}", rec.homelands.join(", "))).weak());
        }
        ui.horizontal(|ui| {
            if !s.is_people() {
                portrait(ui, s, egui::vec2(72.0, 48.0));
            }
            ui.vertical(|ui| {
                ui.label(describe(s));
                match s.extinct {
                    Some((year, life::Extinction::Smitten)) => {
                        ui.colored_label(Color32::from_rgb(255, 120, 90), format!("Smitten by you in year {year}"));
                    }
                    Some((year, life::Extinction::Natural)) => {
                        ui.colored_label(Color32::from_rgb(220, 160, 120), format!("Extinct since year {year}"));
                    }
                    None => {
                        // The people's numbers come from their civilisations.
                        let pop = match (s.is_people(), civ) {
                            (true, Some(c)) => c.total_pop(),
                            _ => b.head_count(s),
                        };
                        ui.label(format!("Population ≈ {}", approx(pop)));
                    }
                }
            });
        });
        if s.custom_name {
            ui.label(RichText::new("Named by you").weak());
        }
        ui.separator();
        let t = &s.traits;
        egui::Grid::new("traits").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
            // Rust: a closure that adds one row; `ui` is passed in as an argument rather than captured, so the closure itself needn't be `mut`.
            let row = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).weak());
                ui.label(v);
                ui.end_row();
            };
            row(ui, "Body mass", mass_text(t.mass_kg));
            row(ui, "Diet", format!("{:.0}% plants, {:.0}% meat", (1.0 - t.carnivory) * 100.0, t.carnivory * 100.0));
            let wet = match t.moist_opt {
                m if m < 0.25 => "dry",
                m if m < 0.6 => "moderate",
                _ => "wet",
            };
            row(ui, "Climate", format!("{:.0} °C (±{:.0}), {wet}", t.temp_opt, t.temp_tol));
            let habitat = match t.forest {
                f if f < 0.35 => "Open country",
                f if f < 0.65 => "Woodland edges",
                _ => "Forest",
            };
            row(ui, "Habitat", habitat.to_string());
            let social = match (t.sociality, t.flight) {
                (x, _) if x < 0.25 => "Solitary",
                (x, _) if x < 0.6 => "Small groups",
                // Rust: a guard on a wildcard pattern: this arm applies to the people whatever the tuple holds.
                _ if s.is_people() => "Bands",
                (_, true) => "Flocks",
                _ => "Herds",
            };
            row(ui, "Lives in", social.to_string());
            let temper = match t.temperament {
                x if x < 0.3 => "Docile",
                x if x < 0.7 => "Wary",
                _ => "Aggressive",
            };
            row(ui, "Temperament", temper.to_string());
            if s.is_alive() {
                row(ui, "Range", format!("{} km²", approx(b.range_km2(s))));
            }
            row(ui, "Native to", s.origin.clone());
            let since = if s.parent.is_none() && s.born == 0 { "Before history".to_string() } else { format!("Year {}", s.born) };
            row(ui, "Appeared", since);
        });
        // Lineage: clickable parent and children.
        ui.separator();
        if s.is_people() {
            ui.label(RichText::new("Your people: one species wherever they live").weak());
            if let Some(c) = civ {
                let n = c.living_cultures().count();
                ui.label(format!("{n} {} · {} polities", if n == 1 { "culture" } else { "cultures" }, c.living_polities().count()));
                if ui.link("Open the chronicle").clicked() {
                    open_cultures = true;
                }
            }
        } else if let Some(pid) = s.parent {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Descended from").weak());
                if ui.link(&b.species[pid as usize].name).clicked() {
                    pick = Some(pid);
                }
            });
        } else {
            ui.label(RichText::new("A founding species of this world").weak());
        }
        if !s.children.is_empty() {
            ui.label(RichText::new("Gave rise to").weak());
            ui.horizontal_wrapped(|ui| {
                for &c in &s.children {
                    let child = &b.species[c as usize];
                    let text = if child.is_alive() { RichText::new(&child.name) } else { RichText::new(&child.name).strikethrough() };
                    if ui.link(text).clicked() {
                        pick = Some(c);
                    }
                }
            });
        }
        ui.separator();
        ui.label("Rename");
        let edit = ui.text_edit_singleline(rename_buf);
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            if (ui.button("Apply").clicked() || enter) && !rename_buf.trim().is_empty() {
                rename = Some(rename_buf.clone());
            }
            if ui.button("Revert").clicked() {
                *rename_buf = s.name.clone();
            }
        });
        if s.is_alive() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Show range").clicked() {
                    show_range = true;
                }
                if ui.button("Centre map here").clicked() {
                    // The densest region's centre, in world cells.
                    if let Some(r) = s.densest_region() {
                        let (rx, ry) = life::env::rxy(r);
                        let c = b.env.cell as u32;
                        centre = Some((rx as u32 * c + c / 2, ry as u32 * c + c / 2));
                    }
                }
            });
            ui.add_space(8.0);
            // Two-step: first click asks, second confirms.
            if untouchable {
                ui.label(RichText::new("They have settled; their fate is their own now.").weak().italics());
            } else if confirming {
                ui.colored_label(Color32::from_rgb(255, 150, 120), format!("Wipe out every {}?", s.name));
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("⚡ Yes, smite them").color(Color32::from_rgb(255, 110, 80))).clicked() {
                        exterminate = true;
                    }
                    if ui.button("Spare them").clicked() {
                        spare = true;
                    }
                });
            } else if ui.button(RichText::new("⚡ Exterminate…").color(Color32::from_rgb(255, 130, 100))).clicked() {
                ask_exterminate = true;
            }
        }
    });
    // Apply deferred actions now that the borrows of `b` and the rename buffer have ended.
    if let Some(name) = rename {
        if let Some(b) = game.life.as_mut() {
            b.rename(id, &name);
        }
        game.toast(format!("Renamed to {}", name.trim()), now);
    }
    if exterminate {
        let name = game.life.as_ref().map(|b| b.species[id as usize].name.clone()).unwrap_or_default();
        if let Some(b) = game.life.as_mut() {
            b.exterminate(id);
        }
        game.confirm_exterminate = None;
        game.toast(format!("The {name} are no more"), now);
    } else if ask_exterminate {
        game.confirm_exterminate = Some(id);
    } else if spare {
        game.confirm_exterminate = None;
    }
    if show_range {
        game.overlay = Overlay::Range;
    }
    if let Some(c) = centre {
        game.center_on = Some(c);
    }
    if let Some(p) = pick {
        game.select_species(Some(p));
    }
    if close {
        game.species_sel = None;
    }
    if open_cultures {
        game.chronicle_open = true;
    }
}

/// Every species, grouped, with a search box and recent history.
pub fn bestiary_window(ctx: &egui::Context, game: &mut Game) {
    if !game.bestiary_open {
        return;
    }
    let Some(b) = game.life.as_ref() else { return };
    let mut open = true;
    let mut pick: Option<u32> = None;
    let filter = game.bestiary_filter.to_lowercase();
    egui::Window::new("Bestiary").open(&mut open).default_size([320.0, 480.0]).show(ctx, |ui| {
        let living = b.living().count();
        let extinct = b.species.len() - living;
        ui.label(format!("{living} living species · {extinct} extinct · year {}", thousands(b.year as f64)));
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.text_edit_singleline(&mut game.bestiary_filter);
        });
        ui.checkbox(&mut game.bestiary_extinct, "Show extinct species");
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Groups: fliers first by body plan, then walkers by diet.
            // Rust: an array of (title, test) pairs, where each test is a closure coerced to a function pointer (they capture nothing). `Group` is a type alias, a short name for the tuple type.
            type Group = (&'static str, fn(&Species) -> bool);
            let groups: [Group; 5] = [
                ("Your people", |s| s.is_people()),
                ("Herbivores", |s| !s.is_people() && !s.traits.flight && s.traits.diet() == Diet::Herbivore),
                ("Omnivores", |s| !s.is_people() && !s.traits.flight && s.traits.diet() == Diet::Omnivore),
                ("Carnivores", |s| !s.is_people() && !s.traits.flight && s.traits.diet() == Diet::Carnivore),
                ("Birds", |s| !s.is_people() && s.traits.flight),
            ];
            for (title, test) in groups {
                let mut items: Vec<&Species> = b
                    .species
                    .iter()
                    .filter(|s| test(s))
                    .filter(|s| s.is_alive() || game.bestiary_extinct)
                    .filter(|s| filter.is_empty() || s.name.to_lowercase().contains(&filter) || s.scientific().to_lowercase().contains(&filter))
                    .collect();
                if items.is_empty() {
                    continue;
                }
                // Living first, most numerous first.
                items.sort_by(|x, y| y.is_alive().cmp(&x.is_alive()).then(y.total.total_cmp(&x.total)));
                egui::CollapsingHeader::new(format!("{title} ({})", items.len())).default_open(true).show(ui, |ui| {
                    for s in items {
                        ui.horizontal(|ui| {
                            // Colour swatch.
                            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            let c = s.traits.color;
                            ui.painter().rect_filled(r, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                            let text = if s.is_alive() { RichText::new(&s.name) } else { RichText::new(&s.name).strikethrough().weak() };
                            let resp = ui.selectable_label(game.species_sel == Some(s.id), text).on_hover_text(describe(s));
                            if resp.clicked() {
                                pick = Some(s.id);
                            }
                            if s.is_alive() {
                                ui.label(RichText::new(approx(b.head_count(s))).weak().small());
                            }
                        });
                    }
                });
            }
            // Recent history, newest first.
            egui::CollapsingHeader::new("History").default_open(false).show(ui, |ui| {
                if b.events.is_empty() {
                    ui.label(RichText::new("Nothing yet.").weak());
                }
                // Rust: rev() walks the events backwards; take(60) stops after 60.
                for e in b.events.iter().rev().take(60) {
                    let name = |id: u32| b.species[id as usize].name.as_str();
                    let text = match &e.kind {
                        life::EventKind::Speciation { parent, child } => {
                            format!("Year {}: {} arose from {}", e.year, name(*child), name(*parent))
                        }
                        life::EventKind::Extinction { species, cause } => match cause {
                            life::Extinction::Natural => format!("Year {}: {} died out", e.year, name(*species)),
                            life::Extinction::Smitten => format!("Year {}: {} smitten", e.year, name(*species)),
                        },
                        life::EventKind::Arrival { species, lands } => {
                            format!("Year {}: the {} came forth in {}", e.year, name(*species), lands.join(" and "))
                        }
                    };
                    ui.label(RichText::new(text).small());
                }
            });
        });
    });
    game.bestiary_open = open;
    if let Some(id) = pick {
        game.select_species(Some(id));
    }
}
