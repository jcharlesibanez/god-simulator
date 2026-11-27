//! Panels and dialogs.

use crate::saves;
// Rust: `crate::state` is a sibling module in this binary crate; this imports a type, an enum and a function from it.
use crate::state::{Game, Tool, random_seed};
use bevy_egui::egui::{self, Color32, RichText};
use worldgen::render::MapMode;
use worldgen::{FeatureKind, WorldSize};

// Top toolbar: menus, map-mode toggle, tool picker, brush settings, help.
pub fn top_bar(ui: &mut egui::Ui, game: &mut Game) {
    // Rust: egui passes a child `ui` into each closure; the inner parameter shadows the outer one, so the same name refers to the nested area.
    egui::Panel::top("top_bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("God Simulator").strong());
            ui.separator();
            // Rust: immediate mode in practice: button() draws the button and returns a Response, and .clicked() says whether it was clicked this frame.
            if ui.button("New world…").clicked() {
                game.new_world.open = true;
            }
            let has_world = game.world.is_some();
            if ui.button("Save / Load…").clicked() {
                game.files.open = true;
            }
            // Atlas only makes sense once a world exists.
            if ui.add_enabled(has_world, egui::Button::new("Atlas")).clicked() {
                game.atlas_open = !game.atlas_open;
            }
            ui.separator();

            ui.label("Map:");
            // Rust: passing `&mut game.mode` lets the widget write the new value directly into our state when clicked.
            ui.selectable_value(&mut game.mode, MapMode::Terrain, "🌍 Terrain (1)");
            ui.selectable_value(&mut game.mode, MapMode::Political, "🗺 Political (2)");
            ui.separator();

            ui.label("Tool:");
            ui.selectable_value(&mut game.tool, Tool::Select, "Select (Q)");
            ui.selectable_value(&mut game.tool, Tool::Raise, "Raise land (E)");
            ui.selectable_value(&mut game.tool, Tool::Lower, "Lower land (R)");
            // Brush settings only appear for the brush tools; strength uses a log slider for its wide range.
            if game.tool != Tool::Select {
                ui.add(egui::Slider::new(&mut game.brush_radius, 1.0..=40.0).text("radius"));
                ui.add(
                    egui::Slider::new(&mut game.brush_strength, 100.0..=6000.0)
                        .logarithmic(true)
                        .text("m/s"),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Help button pinned to the right edge.
                if ui.button("?").on_hover_text("Controls").clicked() {
                    game.help_open = !game.help_open;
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

/// Right-hand panel for the selected feature: info + rename.
pub fn selection_panel(ui: &mut egui::Ui, game: &mut Game, now: f64) {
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
                    // Rust: cmp() returns an Ordering; b-vs-a gives descending order.
                    items.sort_by(|a, b| b.cells.cmp(&a.cells));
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
                if let Some(name) = &game.files.confirm_overwrite {
                    if *name == game.files.save_name {
                        ui.colored_label(
                            Color32::from_rgb(255, 200, 90),
                            "A save with this name exists. Click Save again to overwrite.",
                        );
                    }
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
        if game.recompute_job.is_some() || game.derived_dirty {
            game.toast("Wait for the map to finish updating, then save.", now);
        } else if let Some(w) = &game.world {
            // Rust: match on Result<(), SaveError>: Ok(()) matches success with no value.
            match worldgen::save::save_file(&path, w) {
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
        match worldgen::save::load_file(&path) {
            Ok(w) => {
                game.set_world(w);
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
    // Rust: early return unless a world is being generated.
    let Some(job) = &game.gen_job else { return };
    // Latest stage and fraction from the worker; the window repaints continuously below.
    let (stage, frac) = job.progress();
    egui::Window::new("Creating world")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(320.0);
            ui.vertical_centered(|ui| {
                ui.heading("Creating world");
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
                ("Q / E / R", "Select / raise / lower land"),
                ("Click", "Select an ocean, sea, lake or landmass"),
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
        if i.key_pressed(egui::Key::E) {
            game.tool = Tool::Raise;
        }
        if i.key_pressed(egui::Key::R) {
            game.tool = Tool::Lower;
        }
        if i.key_pressed(egui::Key::Escape) {
            game.selection = None;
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
fn thousands(v: f64) -> String {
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
