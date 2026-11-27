//! Game state shared by the UI and map view.

use crate::jobs::Job;
use bevy::prelude::Resource;
use bevy_egui::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use worldgen::render::{self, MapMode};
use worldgen::{World, WorldParams};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
// What a left click/drag on the map does.
pub enum Tool {
    Select,
    Raise,
    Lower,
}

pub struct View {
    /// World-cell coordinates at the centre of the map viewport.
    pub cx: f32,
    pub cy: f32,
    /// Screen points per cell.
    pub zoom: f32,
    /// Fit to the viewport on the next frame (after a new world loads).
    pub needs_fit: bool,
}

// State of the New World dialog (seed kept as text so the field can be edited freely).
pub struct NewWorldDialog {
    pub open: bool,
    pub params: WorldParams,
    pub seed_text: String,
}

// State of the Save/Load dialog; confirm_overwrite holds a name awaiting "overwrite?" confirmation.
pub struct FilesDialog {
    pub open: bool,
    pub save_name: String,
    pub confirm_overwrite: Option<String>,
}

/// GPU textures for each map mode, plus the CPU-side pixels used for partial
/// updates while brushing.
#[derive(Default)]
pub struct Layers {
    // Uploaded texture and CPU pixels per mode, and modes needing a full re-render.
    pub tex: HashMap<MapMode, TextureHandle>,
    pub pixels: HashMap<MapMode, Vec<u8>>,
    pub stale: HashSet<MapMode>,
    // Selection highlight texture and the (feature, version) it was drawn for.
    pub selection_tex: Option<TextureHandle>,
    pub selection_key: Option<(u32, u64)>,
    /// Bumped whenever the world's derived data changes wholesale.
    pub version: u64,
}

// Map textures: smooth filtering, and Repeat wrapping so the map tiles east-west.
pub const MAP_TEX: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Linear,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::Repeat,
    mipmap_mode: None,
};

// Selection overlay: crisp pixels when zoomed in.
const OVERLAY_TEX: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Nearest,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::Repeat,
    mipmap_mode: None,
};

impl Layers {
    // Mark both map modes for full re-render and invalidate the selection overlay.
    pub fn invalidate_all(&mut self) {
        self.stale.insert(MapMode::Terrain);
        self.stale.insert(MapMode::Political);
        self.version += 1;
    }

    /// Makes sure `mode`'s texture exists and is current; returns its id.
    pub fn texture(&mut self, ctx: &egui::Context, world: &World, mode: MapMode) -> egui::TextureId {
        // Re-render if marked stale or never created.
        if self.stale.remove(&mode) || !self.tex.contains_key(&mode) {
            let px = render::render(world, mode);
            let img = ColorImage::from_rgba_unmultiplied([world.grid.width, world.grid.height], &px);
            match self.tex.get_mut(&mode) {
                // Reuse the existing GPU texture if there is one, otherwise create it.
                Some(t) => t.set(img, MAP_TEX),
                None => {
                    let name = format!("map-{mode:?}");
                    self.tex.insert(mode, ctx.load_texture(name, img, MAP_TEX));
                }
            }
            // Keep the pixels for cheap partial updates later.
            self.pixels.insert(mode, px);
        }
        self.tex[&mode].id()
    }

    /// Re-renders rows `y0..y1` of the active mode after a brush stroke; other
    /// modes are re-rendered in full when next shown.
    pub fn update_rows(&mut self, world: &World, mode: MapMode, y0: usize, y1: usize) {
        for m in [MapMode::Terrain, MapMode::Political] {
            // Inactive modes just get flagged for a full redraw later.
            if m != mode {
                self.stale.insert(m);
            }
        }
        // A full re-render is already pending, so a partial update is pointless.
        if self.stale.contains(&mode) {
            return;
        }
        let (Some(px), Some(tex)) = (self.pixels.get_mut(&mode), self.tex.get_mut(&mode)) else {
            return;
        };
        let w = world.grid.width;
        let y1 = y1.min(world.grid.height);
        if y0 >= y1 {
            return;
        }
        // Re-render just the affected rows and upload only that strip to the GPU.
        render::render_rows(world, mode, y0, y1, px);
        let img = ColorImage::from_rgba_unmultiplied([w, y1 - y0], &px[y0 * w * 4..y1 * w * 4]);
        tex.set_partial([0, y0], img, MAP_TEX);
    }

    /// Highlight overlay for the selected feature.
    pub fn selection(&mut self, ctx: &egui::Context, world: &World, sel: u32) -> egui::TextureId {
        let key = (sel, self.version);
        // Rebuild only when the selection or the world changed.
        if self.selection_key != Some(key) || self.selection_tex.is_none() {
            // Start fully transparent.
            let mut px = vec![0u8; world.grid.len() * 4];
            let g = world.grid;
            for i in 0..g.len() {
                if world.feature_of[i] == sel {
                    // Brighter outline on the feature's edge, soft fill inside.
                    let mut edge = false;
                    g.for_n4(i, |j| edge |= world.feature_of[j] != sel);
                    let c = if edge { [255, 214, 64, 255] } else { [255, 226, 110, 70] };
                    px[i * 4..i * 4 + 4].copy_from_slice(&c);
                }
            }
            let img = ColorImage::from_rgba_unmultiplied([g.width, g.height], &px);
            match &mut self.selection_tex {
                Some(t) => t.set(img, OVERLAY_TEX),
                None => self.selection_tex = Some(ctx.load_texture("selection", img, OVERLAY_TEX)),
            }
            self.selection_key = Some(key);
        }
        self.selection_tex.as_ref().unwrap().id()
    }
}

#[derive(Resource)]
// All game state, stored as a Bevy resource.
pub struct Game {
    pub world: Option<World>,
    pub mode: MapMode,
    pub view: View,
    pub layers: Layers,
    pub selection: Option<u32>,
    pub rename_buf: String,
    pub tool: Tool,
    pub brush_radius: f32,
    /// Metres per second at the brush centre.
    pub brush_strength: f32,
    pub new_world: NewWorldDialog,
    // A world being generated in the background.
    pub gen_job: Option<Job<World>>,
    /// (edit generation it was started from, job)
    pub recompute_job: Option<(u64, Job<World>)>,
    // Terrain changed and climate/rivers/features need recomputing; brushing = mouse held with a brush tool.
    pub derived_dirty: bool,
    pub brushing: bool,
    pub files: FilesDialog,
    pub atlas_open: bool,
    pub atlas_filter: String,
    // Brief message and when it was shown; hovered cell; a cell to centre the view on next frame.
    pub toast: Option<(String, f64)>,
    pub hover: Option<usize>,
    pub center_on: Option<(u32, u32)>,
    pub help_open: bool,
}

// A new seed from the current time.
pub fn random_seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    // Mix, and keep seeds short enough to type comfortably.
    let mut r = worldgen::rng::Rng::new(t);
    r.next_u64() % 1_000_000_000
}

impl Default for Game {
    fn default() -> Self {
        // Start with a random seed and default settings, in Select mode, terrain view.
        let params = WorldParams { seed: random_seed(), ..Default::default() };
        Game {
            world: None,
            mode: MapMode::Terrain,
            view: View { cx: 0.0, cy: 0.0, zoom: 1.0, needs_fit: true },
            layers: Layers::default(),
            selection: None,
            rename_buf: String::new(),
            tool: Tool::Select,
            brush_radius: 8.0,
            brush_strength: 1500.0,
            new_world: NewWorldDialog {
                open: false,
                seed_text: params.seed.to_string(),
                params,
            },
            gen_job: None,
            recompute_job: None,
            derived_dirty: false,
            brushing: false,
            files: FilesDialog { open: false, save_name: String::new(), confirm_overwrite: None },
            atlas_open: false,
            atlas_filter: String::new(),
            toast: None,
            hover: None,
            center_on: None,
            help_open: false,
        }
    }
}

impl Game {
    // Generate a world on a background thread.
    pub fn start_generation(&mut self, params: WorldParams) {
        self.gen_job = Some(Job::spawn(move |progress| {
            worldgen::generate_with_progress(&params, progress)
        }));
    }

    // Install a new world and reset everything tied to the old one.
    pub fn set_world(&mut self, world: World) {
        self.files.save_name = default_save_name(&world);
        self.world = Some(world);
        self.selection = None;
        self.derived_dirty = false;
        self.recompute_job = None;
        self.layers.invalidate_all();
        self.view.needs_fit = true;
    }

    // Show a short message.
    pub fn toast(&mut self, msg: impl Into<String>, now: f64) {
        self.toast = Some((msg.into(), now));
    }

    // Select a feature and preload its name into the rename box.
    pub fn select(&mut self, id: Option<u32>) {
        self.selection = id;
        if let (Some(id), Some(w)) = (id, &self.world) {
            self.rename_buf = w.features[id as usize].name.clone();
        }
    }
}

fn default_save_name(world: &World) -> String {
    // Name the save after the biggest continent.
    world
        .features
        .iter()
        .filter(|f| !f.kind.is_water())
        .max_by_key(|f| f.cells)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| format!("world-{}", world.params.seed))
}
