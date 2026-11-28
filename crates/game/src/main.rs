//! God Simulator — Milestone 4: a generated world (terrain & political map
//! modes, renaming, terrain editing, save/load) with evolving animal life,
//! an intelligent species the player draws, the local AI paints and the
//! player places, and the civilisations that species builds on its own:
//! cultures, technology from local materials, settlements, polities, wars,
//! and a chronicle written by a local language model.
//!
//! Bevy hosts the window, input and frame loop (and will host the life/civ
//! simulation in later phases); the map itself is drawn through egui as a
//! wrapped texture, which keeps the east-west wrap trivial.

// Game modules: background jobs, the map widget, save slots, game state, and UI panels.
// Rust: this is a binary crate (an executable), so its root is main.rs. `mod x;` (no pub) declares private modules from x.rs.
mod civ_ui;
mod designer;
mod fonts;
mod herds;
mod jobs;
mod map_view;
mod painter;
mod saves;
mod scribe;
mod sketch;
mod state;
mod ui;

// Rust: a "prelude" module gathers a library's most common items so one glob import brings them all in.
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use jobs::Job;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};
use state::Game;

/// Dev/testing automation from the command line:
/// `--demo` selects the biggest continent, raises a new island and opens the
/// atlas; `--screenshot <file.png>` captures the window and quits.
// Rust: derive(Resource) is Bevy's own derive macro: it lets this struct be stored as global data in the Bevy app. Default makes every field zero/false/None.
#[derive(Resource, Default)]
struct DevAutomation {
    // Flags from the command line, plus timing state for the screenshot sequence.
    demo: bool,
    demo_done: bool,
    // Rust: Option<T> is Rust's replacement for null: either Some(value) or None, and the compiler forces you to handle both.
    screenshot: Option<String>,
    ready_since: Option<f64>,
    shot_at: Option<f64>,
    /// `--years N`: run the simulation at full speed until year N before the screenshot.
    years: Option<u64>,
    /// `--closeup`: zoom into the most species-rich region so herds show.
    closeup: bool,
    /// `--pick-species`: select the most widespread species (shows its panel and range).
    pick_species: bool,
    /// `--zoom Z`: screen points per cell for --closeup (default: a region ~150 px across).
    zoom: Option<f32>,
    /// Whether the closeup / species pick has been done.
    staged: bool,
    /// `--history N`: once the people live, run N more years flat out before the screenshot.
    history: Option<u64>,
    /// Year the people were placed (to count `--history` from), once known.
    history_from: Option<u64>,
    /// `--select-polity`: select the most populous polity; `--chronicle`: open the chronicle.
    select_polity: bool,
    /// `--select-culture`: select the most advanced culture instead.
    select_culture: bool,
    chronicle: bool,
    /// `--progress`: open the progress window.
    progress: bool,
    /// `--civ-overlay technology|cultures|population`.
    civ_overlay: Option<String>,
    /// `--live S`: after `--history`, let the game run normally for S seconds (the scribe catches up) before the screenshot.
    live: Option<f64>,
    live_since: Option<f64>,
    /// `--people-demo <stage>`: walk through Your People with a ready-made sketch,
    /// stopping at draw | portrait | nature | homelands | placed (for screenshots).
    people_demo: Option<String>,
    /// How far the demo has got (0 = not started), and whether it has reached its stop.
    people_stage: u8,
    people_done: bool,
}

fn main() {
    // Build the Bevy app: dark background, a 1600×900 window, egui for UI, and our systems.
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)))
        // Rust: builder pattern — each method takes the App and returns it, so calls chain. `..default()` fills the remaining fields with defaults.
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "God Simulator".into(),
                resolution: (1600u32, 900u32).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .init_resource::<Game>()
        .add_systems(Startup, setup)
        // Every frame: collect finished background work and run any dev automation; draw UI in egui's pass.
        // Rust: Bevy "systems" are plain functions. Bevy reads their parameter types (ResMut<Game>, Res<Time>, ...) to decide what data to pass in.
        // Rust: a tuple of systems; `.chain()` makes them run in this order each frame.
        .add_systems(Update, (poll_jobs, run_sim, dev_automation).chain())
        .add_systems(EguiPrimaryContextPass, ui_system)
        .run();
}

// Rust: ResMut<Game> is a smart pointer granting mutable access to the Game resource; it auto-dereferences, so game.field works directly.
fn setup(mut commands: Commands, mut game: ResMut<Game>) {
    // Bevy needs a camera to render anything (egui draws on top of it).
    commands.spawn(Camera2d);
    let args: Vec<String> = std::env::args().collect();
    // Read the dev flags; --screenshot takes the next argument as the file name.
    commands.insert_resource(DevAutomation {
        demo: args.iter().any(|a| a == "--demo"),
        // Rust: position() finds the index of the first match (an Option); and_then() chains another Option-returning step; cloned() turns Option<&String> into Option<String>.
        screenshot: args
            .iter()
            .position(|a| a == "--screenshot")
            .and_then(|i| args.get(i + 1).cloned()),
        years: args.iter().position(|a| a == "--years").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()),
        closeup: args.iter().any(|a| a == "--closeup"),
        pick_species: args.iter().any(|a| a == "--pick-species"),
        zoom: args.iter().position(|a| a == "--zoom").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()),
        people_demo: args.iter().position(|a| a == "--people-demo").and_then(|i| args.get(i + 1).cloned()),
        history: args.iter().position(|a| a == "--history").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()),
        select_polity: args.iter().any(|a| a == "--select-polity"),
        select_culture: args.iter().any(|a| a == "--select-culture"),
        chronicle: args.iter().any(|a| a == "--chronicle"),
        progress: args.iter().any(|a| a == "--progress"),
        civ_overlay: args.iter().position(|a| a == "--civ-overlay").and_then(|i| args.get(i + 1).cloned()),
        live: args.iter().position(|a| a == "--live").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()),
        ..default()
    });
    // --no-pause: don't stop time at turning points (for automation).
    if args.iter().any(|a| a == "--no-pause") {
        game.auto_pause = false;
    }
    // Command line: --seed <n>, --size small|medium|large, --political, --load <file>
    // Value following a flag, e.g. `--seed 42` → "42".
    // Rust: this closure returns Option<&String> that borrows from `args`, so `args` must outlive it — the compiler checks that.
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    // Rust: parse() works out its target type from use (the u64 seed field). It returns Result; .ok() turns that into Option, discarding the error.
    if let Some(seed) = arg("--seed").and_then(|s| s.parse().ok()) {
        game.new_world.params.seed = seed;
    }
    if let Some(size) = arg("--size") {
        game.new_world.params.size = match size.as_str() {
            "small" => worldgen::WorldSize::Small,
            "large" => worldgen::WorldSize::Large,
            _ => worldgen::WorldSize::Medium,
        };
    }
    if args.iter().any(|a| a == "--political") {
        game.mode = worldgen::render::MapMode::Political;
    }
    // --bestiary opens the species list once life exists.
    game.bestiary_open = args.iter().any(|a| a == "--bestiary");
    // --overlay vegetation|biodiversity|range
    if let Some(o) = arg("--overlay") {
        use life::render::Overlay;
        game.overlay = match o.as_str() {
            "vegetation" => Overlay::Vegetation,
            "biodiversity" => Overlay::Biodiversity,
            "range" => Overlay::Range,
            _ => Overlay::Off,
        };
    }
    // Loading a save skips generation; on failure, log it and fall back to a new world.
    if let Some(path) = arg("--load") {
        // Rust: match on a Result: Ok(w) binds the world, Err(e) binds the error.
        match civ::save::load_file(std::path::Path::new(path)) {
            // Rust: a struct pattern pulls all three fields out of the Planet at once.
            Ok(civ::save::Planet { world, life, civ }) => {
                game.set_world(world, life, civ);
                return;
            }
            // Rust: error! is Bevy's logging macro, re-exported from the `tracing` crate.
            Err(e) => error!("could not load {path}: {e}"),
        }
    }
    // Start with a freshly generated world so there's something to look at.
    let params = game.new_world.params.clone();
    game.start_generation(params);
}

/// Collects finished background work.
fn poll_jobs(mut game: ResMut<Game>, time: Res<Time>) {
    let now = time.elapsed_secs_f64();
    // World generation finished: install it and sync the New World dialog to its params.
    // Rust: as_ref() turns &Option<Job> into Option<&Job> so we can look without taking it. Passing `Job::poll` names a method as a function value.
    if let Some(world) = game.gen_job.as_ref().and_then(Job::poll) {
        game.gen_job = None;
        game.new_world.seed_text = world.params.seed.to_string();
        game.new_world.params = world.params.clone();
        game.set_world(world, None, None);
        game.toast("A new world is born", now);
    }
    // Life finished generating: install it, adapted to the world as it is now
    // (the player may have sculpted terrain while it was being generated).
    if let Some(mut b) = game.life_job.as_ref().and_then(Job::poll) {
        game.life_job = None;
        if let Some(w) = &game.world {
            b.refresh_env(w);
        }
        game.life = Some(b);
        game.toast("Life has taken hold", now);
    }

    // Recompute climate/rivers/features after terrain edits, in the background.
    // Rust: matching on a reference (&game.recompute_job) binds the fields as references too, so nothing is moved out.
    // Rust: a "let chain": `if let PATTERN = x && cond && let ...` runs the block only when every pattern matches and every condition holds (one `if` instead of nested ones).
    if let Some((gen_at_start, job)) = &game.recompute_job
        && let Some(fresh) = job.poll() {
            // Rust: copy the value out now, because the next line modifies game.recompute_job and the borrow of it has to end first.
            let gen_at_start = *gen_at_start;
            game.recompute_job = None;
            let current = game.world.as_ref().map(|w| w.edit_generation);
            // Only accept the result if nobody edited the world since the job started.
            if current == Some(gen_at_start) {
                // Keep the selection on "the same" feature by name.
                // Rust: the `?` inside this closure returns None from the closure (not from poll_jobs) if there is no world.
                let sel_name = game
                    .selection
                    .and_then(|s| game.world.as_ref()?.features.get(s as usize))
                    .map(|f| f.name.clone());
                game.selection = sel_name
                    .and_then(|n| fresh.features.iter().find(|f| f.name == n).map(|f| f.id));
                // Life adapts to the new terrain and climate, and so do the people (before they settle).
                // Rust: game is a ResMut; `&mut *game` gives a plain &mut Game whose fields can be borrowed separately.
                let g = &mut *game;
                if let Some(b) = g.life.as_mut() {
                    b.refresh_env(&fresh);
                    if let Some(c) = g.civ.as_mut() {
                        c.prepare(&fresh, b);
                    }
                }
                // Swap in the recomputed world and redraw the map textures.
                game.world = Some(fresh);
                game.layers.invalidate_all();
            } else {
                // The player kept editing while we worked; go again.
                game.derived_dirty = true;
            }
        }
    // Civilisation begins as soon as the player's people live in the world
    // (and begins anew if they died out and the player made another people).
    let game_ref = &mut *game;
    if let (Some(w), Some(b)) = (game_ref.world.as_ref(), game_ref.life.as_mut()) {
        let need = match &game_ref.civ {
            None => b.people().is_some(),
            Some(c) => !c.alive(b) && b.people().is_some(),
        };
        if need {
            game_ref.civ = civ::Civ::begin(w, b);
            game_ref.slowed = false;
        }
    }
    // The scribe: send the next request to the language model, apply finished answers.
    scribe::Scribe::step(game_ref);

    // Start a recompute once the player lets go of the brush (one job at a time).
    if game.derived_dirty && !game.brushing && game.recompute_job.is_none()
        && let Some(w) = game.world.clone() {
            game.derived_dirty = false;
            // Remember which edit this snapshot reflects, to detect staleness later.
            let gen_at_start = w.edit_generation;
            game.recompute_job = Some((
                gen_at_start,
                // Rust: `move` makes the closure take ownership of `w`, so it can be sent to another thread. Without it, the closure would borrow `w`, which can't outlive this function.
                Job::spawn(move |_| {
                    let mut w = w;
                    w.recompute_derived();
                    w
                }),
            ));
        }
}

/// Advances life by however many years the clock owes, within a time budget
/// per frame so the window stays responsive.
fn run_sim(mut game: ResMut<Game>, time: Res<Time>) {
    let game = &mut *game;
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs_f64();
    // Rust: let-else: stop here unless there's a biosphere, borrowed mutably out of `game`.
    let Some(life) = game.life.as_mut() else { return };
    let Some(world) = game.world.as_ref() else { return };
    let sim = &mut game.sim;
    if sim.paused {
        sim.measured = 0.0;
        return;
    }
    sim.anim += dt;
    // Owe the simulation years in proportion to real time (capped, so a stalled frame doesn't trigger a burst).
    sim.owed += state::SPEEDS[sim.speed] * dt.min(0.25);
    let start = std::time::Instant::now();
    // Rust: `while cond { ... }` loops while the condition holds; here: years owed and under 12 ms spent this frame.
    while sim.owed >= 1.0 && start.elapsed().as_secs_f64() < 0.012 {
        life.tick();
        // Rust: `if let Some(c) = game.civ.as_mut()` borrows the civilisation mutably for just this block.
        if let Some(c) = game.civ.as_mut() {
            c.tick(world, life);
            // A turning point of history: stop right there so the player sees it.
            let turning = c.take_turning();
            if !turning.is_empty() {
                game.events.extend(turning);
                if game.auto_pause {
                    sim.paused = true;
                    sim.owed = 0.0;
                    break;
                }
            }
        }
        sim.owed -= 1.0;
        sim.window_years += 1;
    }
    // The first village: history speeds are slower than evolution's, so time slows down (once).
    if !game.slowed && game.civ.as_ref().is_some_and(|c| c.settled()) {
        game.slowed = true;
        sim.speed = sim.speed.min(1);
        game.toast = Some(("The first village rises: time slows to the pace of history".into(), now));
    }
    // If we fell behind, forget the backlog rather than trying to catch up later.
    sim.owed = sim.owed.min(1.0);
    // Measure the real speed over one-second windows.
    if now - sim.window_start >= 1.0 {
        sim.measured = sim.window_years as f64 / (now - sim.window_start);
        sim.window_years = 0;
        sim.window_start = now;
    }
}

// Rust: a Bevy system can return Result; `?` below returns early if the egui context isn't ready.
// Rust: Local<bool> is per-system state Bevy keeps between calls (starts false); used here to install fonts once.
fn ui_system(mut contexts: EguiContexts, mut game: ResMut<Game>, time: Res<Time>, mut fonts_ready: Local<bool>) -> Result {
    // egui context for this frame, plus the clock.
    let ctx = contexts.ctx_mut()?.clone();
    // egui switches to new fonts at the start of the next frame, so install them and skip drawing this one.
    if !*fonts_ready {
        fonts::install(&ctx);
        *fonts_ready = true;
        ctx.request_repaint();
        return Ok(());
    }
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    // Rust: `&mut *game` reborrows the Game inside ResMut as a plain &mut Game. That lets helpers take &mut Game and lets the compiler see disjoint field borrows.
    let game = &mut *game;

    // Finished portraits, and textures for the people's portrait and icon.
    designer::poll(&ctx, game);
    designer::sync_art(&ctx, game);
    // Keyboard shortcuts first, so they apply before widgets read state.
    ui::shortcuts(&ctx, game);

    // Root UI covering the whole window on the background layer; panels are carved out of it.
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    ui::top_bar(&mut root, game);
    ui::status_bar(&mut root, game);
    ui::selection_panel(&mut root, game, now);
    // Whatever space is left goes to the map.
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        // Rust: the closure captures `game` mutably for the duration of this call only.
        .show(&mut root, |ui| map_view::show(ui, game, dt, now));

    // Floating windows and overlays.
    ui::atlas_window(&ctx, game);
    ui::bestiary_window(&ctx, game);
    civ_ui::chronicle_window(&ctx, game);
    civ_ui::progress_window(&ctx, game);
    civ_ui::event_card(&ctx, game, now);
    designer::window(&ctx, game, now);
    ui::new_world_dialog(&ctx, game);
    ui::files_dialog(&ctx, game, now);
    ui::help_window(&ctx, game);
    ui::progress_overlay(&ctx, game);
    ui::toast(&ctx, game, now);

    // egui only repaints on input; keep repainting while background work or brushing is under way.
    // Running time animates herds and moves the year counter.
    let sim_running = game.life.is_some() && !game.sim.paused;
    // Rust: matches! tests a value against a pattern and gives a bool.
    let painter_waking = game.designer.open && matches!(game.painter.status(), painter::Status::Loading(_));
    // The scribe's answers and new borders arrive in the background too.
    let civ_working = game.scribe.busy() || game.layers.territory_job.is_some() || matches!(game.scribe.status(), scribe::Status::Starting(_));
    if game.recompute_job.is_some() || game.brushing || game.life_job.is_some() || sim_running || game.designer.job.is_some() || painter_waking || civ_working {
        ctx.request_repaint();
    }
    // Rust: () is the "unit" type, meaning no value; Ok(()) means success with nothing to return.
    Ok(())
}

/// One step of the scripted Your People demo; returns true once it has reached `stop`.
fn people_demo(dev: &mut DevAutomation, game: &mut Game, stop: &str, now: f64) -> bool {
    use designer::Step;
    // Rust: `&mut *game` would also work; here `game` is already a plain &mut Game.
    match dev.people_stage {
        // Open the designer with a ready-made sketch and description.
        0 => {
            designer::open(game);
            designer::demo_sketch(&mut game.designer);
            game.designer.description = "a furry upright creature with long arms and a tail".into();
            dev.people_stage = 1;
            false
        }
        // Wait for the painter to wake, then ask for portraits.
        1 => match game.painter.status() {
            painter::Status::Loading(_) | painter::Status::Off => false,
            painter::Status::Failed(e) => {
                error!("people demo: painter unavailable: {e}");
                true
            }
            painter::Status::Ready(_) => {
                if stop == "draw" {
                    return true;
                }
                // Rust: two fields borrowed at once: the designer mutably, the painter immutably.
                designer::start_painting(&mut game.designer, &game.painter);
                dev.people_stage = 2;
                false
            }
        },
        // Wait for the portraits and pick the first one with a usable cut-out.
        2 => {
            let d = &mut game.designer;
            if d.job.is_some() {
                return false;
            }
            d.chosen = d.variants.iter().position(|v| v.cut.is_some());
            if d.chosen.is_none() {
                error!("people demo: no usable portrait ({:?})", d.error);
                return true;
            }
            dev.people_stage = 3;
            stop == "portrait"
        }
        3 => {
            game.designer.step = Step::Nature;
            dev.people_stage = 4;
            stop == "nature"
        }
        // Homelands on the two biggest landmasses, with the climate suited to them.
        4 => {
            let Some(b) = game.life.as_ref() else { return false };
            let homes = designer::demo_homelands(b, 2);
            life::people::suit_to(&b.env, &homes, &mut game.designer.traits);
            game.designer.homes = homes;
            game.designer.step = Step::Homelands;
            dev.people_stage = 5;
            stop == "homelands"
        }
        // Bring them forth and zoom in on the first homeland so their bands show.
        5 => {
            designer::bring_forth(game, now);
            if let Some(b) = &game.life {
                game.view.zoom = dev.zoom.unwrap_or(260.0 / b.env.cell as f32);
            }
            dev.people_stage = 6;
            true
        }
        _ => true,
    }
}

fn dev_automation(
    mut commands: Commands,
    mut dev: ResMut<DevAutomation>,
    mut game: ResMut<Game>,
    time: Res<Time>,
    // Rust: MessageWriter lets a system send Bevy messages (events); sending AppExit closes the app.
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs_f64();
    // With --years, run flat out until that year (the screenshot waits for it).
    // Rust: `&mut *game` splits the ResMut into a plain &mut Game so its fields can be borrowed separately.
    let g = &mut *game;
    if let (Some(target), Some(b), Some(w)) = (dev.years, g.life.as_mut(), g.world.as_ref()) {
        let t = std::time::Instant::now();
        while b.year < target && t.elapsed().as_secs_f64() < 0.1 {
            b.tick();
            if let Some(c) = g.civ.as_mut() {
                c.tick(w, b);
            }
        }
    }
    // With --history, once the people live, run that many more years.
    if let (Some(n), Some(b), Some(w), Some(c)) = (dev.history, g.life.as_mut(), g.world.as_ref(), g.civ.as_mut()) {
        let from = *dev.history_from.get_or_insert(b.year);
        let t = std::time::Instant::now();
        while b.year < from + n && t.elapsed().as_secs_f64() < 0.1 {
            b.tick();
            c.tick(w, b);
        }
        // Turning points that piled up while running flat out aren't shown one by one.
        let _ = c.take_turning();
    }
    let years_done = match (dev.years, &game.life) {
        (Some(target), Some(b)) => b.year >= target,
        (Some(_), None) => false,
        (None, _) => true,
    };
    let history_done = match (dev.history, &game.life, dev.history_from) {
        (Some(n), Some(b), Some(from)) => b.year >= from + n,
        (Some(_), _, _) => false,
        (None, _, _) => true,
    };
    // "Idle" = a world and its life are loaded and nothing is computing.
    let idle = game.world.is_some()
        && game.life.is_some()
        && years_done
        && game.gen_job.is_none()
        && game.life_job.is_none()
        && game.recompute_job.is_none()
        && !game.derived_dirty;
    // The Your People demo holds the screenshot back until it reaches its stage.
    if let Some(stop) = dev.people_demo.clone() {
        // Rust: `||` short-circuits, so once the demo is done it isn't stepped any further.
        dev.people_done = dev.people_done || (idle && people_demo(&mut dev, &mut game, &stop, now));
        if !dev.people_done {
            dev.ready_since = None;
            return;
        }
    }
    if dev.history.is_some() && !history_done {
        dev.ready_since = None;
        return;
    }
    // After a --history run: select the biggest polity, open the chronicle, pick a civilisation overlay.
    if dev.history.is_some() && !dev.staged && game.civ.is_some() {
        dev.staged = true;
        dev.ready_since = None;
        let g = &mut *game;
        if dev.select_culture {
            // Rust: `and_then` chains two steps that may each give nothing.
            let lead = g.civ.as_ref().and_then(|c| c.leader());
            g.select_civ(lead.map(state::CivSel::Culture));
        } else if dev.select_polity {
            let best = g.civ.as_ref().and_then(|c| c.living_polities().max_by(|a, b| a.pop.total_cmp(&b.pop)).map(|p| (p.id, p.capital)));
            if let Some((pid, cap)) = best {
                g.select_civ(Some(state::CivSel::Polity(pid)));
                let cell = g.civ.as_ref().map(|c| c.settlements[cap as usize].cell as usize);
                // With --zoom, close in on the capital; otherwise show the whole map.
                if let (Some(cell), Some(w), Some(z)) = (cell, g.world.as_ref(), dev.zoom) {
                    let (x, y) = w.grid.xy(cell);
                    g.center_on = Some((x as u32, y as u32));
                    g.view.zoom = z;
                }
            }
        }
        if dev.zoom.is_none() {
            g.view.needs_fit = true;
        }
        g.chronicle_open = dev.chronicle;
        g.progress_open = dev.progress;
        g.civ_overlay = match dev.civ_overlay.as_deref() {
            Some("technology") => Some(civ::render::CivOverlay::Technology),
            Some("cultures") => Some(civ::render::CivOverlay::Cultures),
            Some("population") => Some(civ::render::CivOverlay::Population),
            _ => None,
        };
        // Pause, so the screenshot shows exactly this moment (unless it should run on for a while).
        g.sim.paused = dev.live.is_none();
        g.event_card = None;
        g.events.clear();
        return;
    }
    // --live: keep running normally for a while first.
    if let Some(secs) = dev.live
        && dev.staged {
            let since = *dev.live_since.get_or_insert(now);
            if now - since < secs {
                dev.ready_since = None;
                return;
            }
            if !game.sim.paused {
                game.sim.paused = true;
                let c = game.civ.as_ref();
                info!(
                    "live run done: {:.0} years/s measured, {} asks waiting, {} answered",
                    game.sim.measured,
                    c.map_or(0, |c| c.asks_waiting()),
                    game.scribe.answered
                );
            }
        }
    // Once idle: optionally select the most widespread species and/or zoom in on the richest region.
    if idle && (dev.closeup || dev.pick_species) && !dev.staged {
        dev.staged = true;
        dev.ready_since = None;
        // Read what we need from the biosphere first, then change `game` (two borrows can't overlap).
        // Rust: unwrap() is fine: `idle` guarantees the biosphere exists.
        let b = game.life.as_ref().unwrap();
        let widest = b.living().max_by_key(|s| s.range).map(|s| s.id);
        let rich = b.richness();
        let c = b.env.cell as u32;
        // Rust: max_by on (index, value) pairs with total_cmp, since floats have no plain max.
        let richest = rich.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).map(|(r, _)| life::env::rxy(r));
        if dev.pick_species {
            game.select_species(widest);
        }
        if let (true, Some((rx, ry))) = (dev.closeup, richest) {
            game.center_on = Some((rx as u32 * c + c / 2, ry as u32 * c + c / 2));
            // Zoom so a region is ~150 px across, unless --zoom says otherwise.
            game.view.zoom = dev.zoom.unwrap_or(150.0 / c as f32);
        }
    }
    // Demo: run once, as soon as the first world is ready.
    if dev.demo && !dev.demo_done && idle {
        dev.demo_done = true;
        let game = &mut *game;
        // Rust: as_mut() gives Option<&mut World>; unwrap() is safe because `idle` checked that a world exists.
        let w = game.world.as_mut().unwrap();
        // The biggest landmass, to select later.
        let cont = w.features.iter().filter(|f| !f.kind.is_water()).max_by_key(|f| f.cells).map(|f| f.id);
        // Raise an island in the deepest water near the view centre.
        let g = w.grid;
        // Rust: `if let Some(i) = ...` runs the block only if a deep-ocean cell was found.
        if let Some(i) = (0..g.len()).filter(|&i| w.elevation[i] < -3000.0).min_by_key(|&i| {
            let (x, y) = g.xy(i);
            (g.dx(x as f32, g.width as f32 / 2.0).abs() as i64) + (y as i64 - g.height as i64 / 2).abs()
        }) {
            let (x, y) = g.xy(i);
            // Raise it 12 times into an island, redraw those rows, and queue a recompute.
            for _ in 0..12 {
                w.apply_brush(x as f32, y as f32, 10.0, 900.0);
            }
            game.layers.update_rows(w, game.mode, y.saturating_sub(14), y + 14);
            game.derived_dirty = true;
        }
        // Select the continent with a sample rename typed in, and open the atlas.
        game.select(cont);
        if let Some(c) = cont {
            game.rename_buf = "Typing a new name".into();
            // Rust: `let _ = x;` explicitly ignores a value (here, to silence an unused-variable warning).
            let _ = c;
        }
        // Restart the screenshot timer since the world just changed.
        game.atlas_open = true;
        dev.ready_since = None;
        return;
    }
    // Rust: clone the path so we don't hold a borrow of `dev` while modifying it below.
    if let Some(path) = dev.screenshot.clone() {
        // Wait until everything has settled.
        if !idle || (dev.demo && !dev.demo_done) {
            dev.ready_since = None;
            return;
        }
        // After 1.5 s of idle, take the screenshot; 1.5 s after that, quit.
        // Rust: get_or_insert stores `now` if the Option is None, then returns a &mut to the value; `*` copies it out.
        let since = *dev.ready_since.get_or_insert(now);
        if dev.shot_at.is_none() && now - since > 1.5 {
            // Rust: Commands queue changes to the Bevy world (spawning entities, etc.) and apply them after the system finishes.
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            dev.shot_at = Some(now);
        }
        // Rust: is_some_and tests the value inside an Option with a closure (false for None).
        if dev.shot_at.is_some_and(|t| now - t > 1.5) {
            exit.write(AppExit::Success);
        }
    }
}
