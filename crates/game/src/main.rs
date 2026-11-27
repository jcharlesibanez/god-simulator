//! God Simulator — Milestone 1: world generation, terrain & political map
//! modes, renaming, terrain editing, save/load.
//!
//! Bevy hosts the window, input and frame loop (and will host the life/civ
//! simulation in later phases); the map itself is drawn through egui as a
//! wrapped texture, which keeps the east-west wrap trivial.

// Game modules: background jobs, the map widget, save slots, game state, and UI panels.
mod jobs;
mod map_view;
mod saves;
mod state;
mod ui;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use jobs::Job;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};
use state::Game;

/// Dev/testing automation from the command line:
/// `--demo` selects the biggest continent, raises a new island and opens the
/// atlas; `--screenshot <file.png>` captures the window and quits.
#[derive(Resource, Default)]
struct DevAutomation {
    // Flags from the command line, plus timing state for the screenshot sequence.
    demo: bool,
    demo_done: bool,
    screenshot: Option<String>,
    ready_since: Option<f64>,
    shot_at: Option<f64>,
}

fn main() {
    // Build the Bevy app: dark background, a 1600×900 window, egui for UI, and our systems.
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)))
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
        .add_systems(Update, (poll_jobs, dev_automation))
        .add_systems(EguiPrimaryContextPass, ui_system)
        .run();
}

fn setup(mut commands: Commands, mut game: ResMut<Game>) {
    // Bevy needs a camera to render anything (egui draws on top of it).
    commands.spawn(Camera2d);
    let args: Vec<String> = std::env::args().collect();
    // Read the dev flags; --screenshot takes the next argument as the file name.
    commands.insert_resource(DevAutomation {
        demo: args.iter().any(|a| a == "--demo"),
        screenshot: args
            .iter()
            .position(|a| a == "--screenshot")
            .and_then(|i| args.get(i + 1).cloned()),
        ..default()
    });
    // Command line: --seed <n>, --size small|medium|large, --political, --load <file>
    // Value following a flag, e.g. `--seed 42` → "42".
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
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
    // Loading a save skips generation; on failure, log it and fall back to a new world.
    if let Some(path) = arg("--load") {
        match worldgen::save::load_file(std::path::Path::new(path)) {
            Ok(w) => {
                game.set_world(w);
                return;
            }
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
    if let Some(world) = game.gen_job.as_ref().and_then(Job::poll) {
        game.gen_job = None;
        game.new_world.seed_text = world.params.seed.to_string();
        game.new_world.params = world.params.clone();
        game.set_world(world);
        game.toast("A new world is born", now);
    }

    // Recompute climate/rivers/features after terrain edits, in the background.
    if let Some((gen_at_start, job)) = &game.recompute_job {
        if let Some(fresh) = job.poll() {
            let gen_at_start = *gen_at_start;
            game.recompute_job = None;
            let current = game.world.as_ref().map(|w| w.edit_generation);
            // Only accept the result if nobody edited the world since the job started.
            if current == Some(gen_at_start) {
                // Keep the selection on "the same" feature by name.
                let sel_name = game
                    .selection
                    .and_then(|s| game.world.as_ref()?.features.get(s as usize))
                    .map(|f| f.name.clone());
                game.selection = sel_name
                    .and_then(|n| fresh.features.iter().find(|f| f.name == n).map(|f| f.id));
                // Swap in the recomputed world and redraw the map textures.
                game.world = Some(fresh);
                game.layers.invalidate_all();
            } else {
                // The player kept editing while we worked; go again.
                game.derived_dirty = true;
            }
        }
    }
    // Start a recompute once the player lets go of the brush (one job at a time).
    if game.derived_dirty && !game.brushing && game.recompute_job.is_none() {
        if let Some(w) = game.world.clone() {
            game.derived_dirty = false;
            // Remember which edit this snapshot reflects, to detect staleness later.
            let gen_at_start = w.edit_generation;
            game.recompute_job = Some((
                gen_at_start,
                Job::spawn(move |_| {
                    let mut w = w;
                    w.recompute_derived();
                    w
                }),
            ));
        }
    }
}

fn ui_system(mut contexts: EguiContexts, mut game: ResMut<Game>, time: Res<Time>) -> Result {
    // egui context for this frame, plus the clock.
    let ctx = contexts.ctx_mut()?.clone();
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    let game = &mut *game;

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
        .show(&mut root, |ui| map_view::show(ui, game, dt, now));

    // Floating windows and overlays.
    ui::atlas_window(&ctx, game);
    ui::new_world_dialog(&ctx, game);
    ui::files_dialog(&ctx, game, now);
    ui::help_window(&ctx, game);
    ui::progress_overlay(&ctx, game);
    ui::toast(&ctx, game, now);

    // egui only repaints on input; keep repainting while background work or brushing is under way.
    if game.recompute_job.is_some() || game.brushing {
        ctx.request_repaint();
    }
    Ok(())
}

fn dev_automation(
    mut commands: Commands,
    mut dev: ResMut<DevAutomation>,
    mut game: ResMut<Game>,
    time: Res<Time>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs_f64();
    // "Idle" = a world is loaded and nothing is computing.
    let idle = game.world.is_some()
        && game.gen_job.is_none()
        && game.recompute_job.is_none()
        && !game.derived_dirty;
    // Demo: run once, as soon as the first world is ready.
    if dev.demo && !dev.demo_done && idle {
        dev.demo_done = true;
        let game = &mut *game;
        let w = game.world.as_mut().unwrap();
        // The biggest landmass, to select later.
        let cont = w.features.iter().filter(|f| !f.kind.is_water()).max_by_key(|f| f.cells).map(|f| f.id);
        // Raise an island in the deepest water near the view centre.
        let g = w.grid;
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
            let _ = c;
        }
        // Restart the screenshot timer since the world just changed.
        game.atlas_open = true;
        dev.ready_since = None;
        return;
    }
    if let Some(path) = dev.screenshot.clone() {
        // Wait until everything has settled.
        if !idle || (dev.demo && !dev.demo_done) {
            dev.ready_since = None;
            return;
        }
        // After 1.5 s of idle, take the screenshot; 1.5 s after that, quit.
        let since = *dev.ready_since.get_or_insert(now);
        if dev.shot_at.is_none() && now - since > 1.5 {
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            dev.shot_at = Some(now);
        }
        if dev.shot_at.is_some_and(|t| now - t > 1.5) {
            exit.write(AppExit::Success);
        }
    }
}
