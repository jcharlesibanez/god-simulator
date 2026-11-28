//! Game state shared by the UI and map view.

use crate::jobs::Job;
use life::Biosphere;
use life::render::Overlay;
// Rust: you can import one specific item instead of a whole prelude.
use bevy::prelude::Resource;
// Rust: `self` in an import list imports the module itself too, so both `egui::Foo` and `ColorImage` work.
use bevy_egui::egui::{self, ColorImage, TextureHandle, TextureOptions};
use civ::render::CivOverlay;
use civ::territory::{CostMap, Territory};
use civ::Civ;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use worldgen::labels::LabelPath;
use worldgen::render::{self, MapMode};
use worldgen::rivers::RiverPath;
use worldgen::{World, WorldParams};

// Rust: PartialEq lets us compare tools with ==, e.g. `game.tool == Tool::Raise`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
// What a left click/drag on the map does.
pub enum Tool {
    Select,
    Raise,
    Lower,
    /// Strike down animals under the brush.
    Smite,
}

/// Simulation speeds, in years per second of real time.
pub const SPEEDS: [f64; 4] = [1.0, 5.0, 25.0, 100.0];

/// The passage of time.
pub struct SimClock {
    pub paused: bool,
    /// Index into SPEEDS.
    pub speed: usize,
    /// Fractional years owed to the simulation, carried between frames.
    pub owed: f64,
    /// Seconds of unpaused time, which drives the herd animations.
    pub anim: f64,
    /// Years actually simulated per second (lower than asked if the CPU can't keep up).
    pub measured: f64,
    // Years run since `measured` was last updated, and when that was.
    pub(crate) window_years: u64,
    pub(crate) window_start: f64,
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

/// A texture plus progressively halved copies ("levels of detail"): the full
/// copy is sharp up close, the smaller ones keep the zoomed-out map smooth
/// instead of shimmering (this egui backend doesn't make mipmaps itself).
pub struct Lod {
    pub levels: Vec<TextureHandle>,
    /// CPU copies of every level, kept for partial updates.
    pub rgba: Vec<Vec<u8>>,
    pub sizes: Vec<[usize; 2]>,
    options: TextureOptions,
}

/// Number of levels: full size, half and quarter.
const LOD_LEVELS: usize = 3;

impl Lod {
    /// Uploads `rgba` (`w` × `h`) and its halved copies, reusing `old`'s textures when the size matches.
    // Rust: `old: Option<Lod>` takes ownership of the previous Lod (if any) so its textures can be recycled.
    fn build(ctx: &egui::Context, name: &str, rgba: Vec<u8>, w: usize, h: usize, options: TextureOptions, old: Option<Lod>) -> Lod {
        let mut rgba_levels = vec![rgba];
        let mut sizes = vec![[w, h]];
        for l in 1..LOD_LEVELS {
            let [pw, ph] = sizes[l - 1];
            // Rust: `rgba_levels[l - 1]` borrows the previous level just long enough to downsample it.
            let next = render::downsample(&rgba_levels[l - 1], pw, ph);
            rgba_levels.push(next);
            sizes.push([pw / 2, ph / 2]);
        }
        Lod::from_levels(ctx, name, rgba_levels, sizes, options, old)
    }

    /// Uploads ready-made levels (each half the size of the one before).
    fn from_levels(
        ctx: &egui::Context,
        name: &str,
        rgba_levels: Vec<Vec<u8>>,
        sizes: Vec<[usize; 2]>,
        options: TextureOptions,
        old: Option<Lod>,
    ) -> Lod {
        // Rust: `filter` keeps the old Lod only if its sizes match; `map` then pulls out its textures.
        let mut textures = old.filter(|o| o.sizes == sizes).map(|o| o.levels).unwrap_or_default();
        for (l, px) in rgba_levels.iter().enumerate() {
            let img = ColorImage::from_rgba_unmultiplied(sizes[l], px);
            match textures.get_mut(l) {
                Some(t) => t.set(img, options),
                None => textures.push(ctx.load_texture(format!("{name}-{l}"), img, options)),
            }
        }
        Lod { levels: textures, rgba: rgba_levels, sizes, options }
    }

    /// After rows `p0..p1` of the full-size copy changed: refresh those rows on every level.
    fn update_rows(&mut self, p0: usize, p1: usize) {
        let mut range = (p0, p1.min(self.sizes[0][1]));
        for l in 0..LOD_LEVELS {
            let [w, h] = self.sizes[l];
            if l > 0 {
                // Rows of this level covering the changed rows of the level above (rounding outward).
                range = (range.0 / 2, range.1.div_ceil(2).min(h));
                let [pw, _] = self.sizes[l - 1];
                // Rust: split_at_mut gives two non-overlapping mutable slices of the Vec of levels, so we can read level l-1 while writing level l.
                let (above, here) = self.rgba.split_at_mut(l);
                let (src, dst) = (&above[l - 1], &mut here[0]);
                for y in range.0..range.1 {
                    for x in 0..w {
                        for ch in 0..4 {
                            let px = |xx: usize, yy: usize| src[(yy * pw + xx) * 4 + ch] as u32;
                            let sum = px(2 * x, 2 * y) + px(2 * x + 1, 2 * y) + px(2 * x, 2 * y + 1) + px(2 * x + 1, 2 * y + 1);
                            dst[(y * w + x) * 4 + ch] = ((sum + 2) / 4) as u8;
                        }
                    }
                }
            }
            if range.0 >= range.1 {
                return;
            }
            let img = ColorImage::from_rgba_unmultiplied([w, range.1 - range.0], &self.rgba[l][range.0 * w * 4..range.1 * w * 4]);
            self.levels[l].set_partial([0, range.0], img, self.options);
        }
    }

    /// The level to draw when one full-size texel covers `texel_px` screen pixels:
    /// the sharpest level that isn't squeezed more than 1.6 texels into a pixel.
    pub fn pick(&self, texel_px: f32) -> egui::TextureId {
        let mut per_px = 1.0 / texel_px.max(1e-6);
        for l in 0..self.levels.len() {
            if per_px <= 1.6 || l + 1 == self.levels.len() {
                return self.levels[l].id();
            }
            per_px /= 2.0;
        }
        self.levels[0].id()
    }
}

/// What the background territory job hands back: territory, and its texture's pixels, width and height.
// Rust: a type alias gives a long type a short name; it's the same type, not a new one.
pub type TerritoryResult = (Territory, Vec<u8>, usize, usize);

/// Everything drawn for the map: textures for each map mode and overlay, the
/// water mask they share, and vector data (rivers, label curves).
// Rust: derive(Default) works because every field type has its own default (empty maps and sets, None, 0).
#[derive(Default)]
pub struct Layers {
    // Textures per mode, and modes needing a full re-render.
    // Rust: HashMap<K, V> needs K: Hash + Eq, which is why MapMode derives Hash.
    pub maps: HashMap<MapMode, Lod>,
    pub stale: HashSet<MapMode>,
    /// Which map pixels are water (full detail), and the same at half size for the life overlay.
    pub water: Vec<bool>,
    pub water_half: Vec<bool>,
    // Life overlay texture, its legend, the state it was drawn for, and when.
    pub overlay: Option<Lod>,
    pub overlay_legend: Option<life::render::Legend>,
    pub overlay_key: Option<(Overlay, Option<u32>, u64, u64)>,
    pub overlay_at: f64,
    // Selection highlight texture and the (feature, version) it was drawn for.
    pub selection: Option<Lod>,
    pub selection_key: Option<(u32, u64)>,
    /// Rivers as lines, and a label curve per feature, for the world version in `vectors_key`.
    pub rivers: Vec<RiverPath>,
    pub labels: Vec<Option<LabelPath>>,
    pub vectors_key: Option<u64>,
    /// Bumped whenever the world's derived data changes wholesale.
    pub version: u64,
    /// Travel effort and the coastline wiggle for territory, built once per world version.
    pub costs: Option<(u64, Arc<CostMap>, Arc<worldgen::render::Warp>)>,
    /// Polities cell by cell (with colours and label curves), and its texture for the political map.
    pub territory: Option<Territory>,
    pub territory_job: Option<Job<TerritoryResult>>,
    pub territory_started: f64,
    pub polity_tex: Option<Lod>,
    /// Civilisation overlay texture, its legend, and what it was drawn for (overlay, changes, version).
    pub civ_tex: Option<Lod>,
    pub civ_legend: Option<life::render::Legend>,
    pub civ_key: Option<(CivOverlay, u64, u64)>,
    pub civ_at: f64,
}

// Map textures: smooth filtering, and Repeat wrapping so the map tiles east-west.
// Rust: a const can be a whole struct value, as long as it can be built at compile time.
pub const MAP_TEX: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Linear,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::Repeat,
    mipmap_mode: None,
};

impl Layers {
    // Mark both map modes for full re-render and invalidate the overlays and vectors.
    pub fn invalidate_all(&mut self) {
        self.stale.insert(MapMode::Terrain);
        self.stale.insert(MapMode::Political);
        self.version += 1;
    }

    /// Makes sure `mode`'s textures exist and are current; returns the level
    /// to draw when one map pixel covers `texel_px` screen pixels.
    // Rust: egui::TextureId is a small Copy handle, so we can return it while `self` keeps the TextureHandle that owns the texture.
    pub fn texture(&mut self, ctx: &egui::Context, world: &World, mode: MapMode, texel_px: f32) -> egui::TextureId {
        // Re-render if marked stale or never created.
        if self.stale.remove(&mode) || !self.maps.contains_key(&mode) {
            let r = render::render(world, mode);
            self.set_water(r.water, r.width, r.height);
            // Rust: HashMap::remove hands back ownership of the old Lod (if any) so build() can reuse its textures.
            let old = self.maps.remove(&mode);
            // Rust: {mode:?} formats with Debug, giving e.g. "map-Terrain".
            let lod = Lod::build(ctx, &format!("map-{mode:?}"), r.rgba, r.width, r.height, MAP_TEX, old);
            self.maps.insert(mode, lod);
        }
        // Rust: indexing a HashMap with [&key] panics if the key is missing; it was just inserted above, so it's safe.
        self.maps[&mode].pick(texel_px)
    }

    // Store the full-detail water mask and a half-size copy (a pixel there is water if its 2×2 block is mostly water).
    fn set_water(&mut self, water: Vec<bool>, w: usize, h: usize) {
        let (hw, hh) = (w / 2, h / 2);
        self.water_half = (0..hw * hh)
            .map(|k| {
                let (x, y) = (k % hw, k / hw);
                // Rust: summing bools as numbers (`as u8`) counts how many of the four are water.
                let n = water[2 * y * w + 2 * x] as u8
                    + water[2 * y * w + 2 * x + 1] as u8
                    + water[(2 * y + 1) * w + 2 * x] as u8
                    + water[(2 * y + 1) * w + 2 * x + 1] as u8;
                n >= 2
            })
            .collect();
        self.water = water;
    }

    /// Re-renders cell rows `y0..y1` of the active mode after a brush stroke;
    /// other modes are re-rendered in full when next shown.
    pub fn update_rows(&mut self, world: &World, mode: MapMode, y0: usize, y1: usize) {
        // Rust: iterate over an array literal by value.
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
        let s = render::detail_scale(&world.grid);
        let (p0, p1) = (y0 * s, (y1 * s).min(world.grid.height * s));
        // Rust: let-else: continue only if this mode's textures exist.
        let Some(lod) = self.maps.get_mut(&mode) else { return };
        if p0 >= p1 || self.water.len() != lod.rgba[0].len() / 4 {
            return;
        }
        // Re-render just the affected rows (and their water mask) and upload only that strip to the GPU.
        render::render_rows(world, mode, p0, p1, &mut lod.rgba[0], &mut self.water);
        lod.update_rows(p0, p1);
    }

    /// Rivers and label curves for the current world, recomputed when it changes.
    pub fn vectors(&mut self, world: &World) {
        if self.vectors_key != Some(self.version) {
            self.rivers = worldgen::rivers::trace(world);
            self.labels = worldgen::labels::label_paths(world);
            self.vectors_key = Some(self.version);
        }
    }

    /// The life overlay texture, rebuilt when what it shows has changed (at
    /// most twice a second while the simulation runs). None when off.
    // Rust: Option<&Biosphere> is "maybe a borrowed biosphere"; callers pass game.life.as_ref().
    #[allow(clippy::too_many_arguments)]
    pub fn life_overlay(
        &mut self,
        ctx: &egui::Context,
        world: &World,
        life: Option<&Biosphere>,
        overlay: Overlay,
        species: Option<u32>,
        now: f64,
        texel_px: f32,
    ) -> Option<egui::TextureId> {
        // Rust: `?` on an Option returns None from this function if there's no biosphere.
        let life = life?;
        if overlay == Overlay::Off || self.water_half.is_empty() {
            return None;
        }
        let key = (overlay, species, life.changes, self.version);
        // Rust: pattern matching on a reference to an Option of a tuple; `..` ignores the remaining tuple fields.
        let same_view = matches!(self.overlay_key, Some((o, s, ..)) if o == overlay && s == species);
        // Redraw if the view changed, or the data changed and half a second has passed.
        let due = !same_view || (self.overlay_key != Some(key) && now - self.overlay_at > 0.5);
        if due || self.overlay.is_none() {
            // The overlay is drawn at half the map's detail (it's soft and translucent anyway).
            let s = render::detail_scale(&world.grid);
            let (w, h) = (world.grid.width * s / 2, world.grid.height * s / 2);
            let (px, legend) = life::render::render(world, life, overlay, species, &self.water_half, w, h);
            // Rust: take() moves the old Lod out of the Option (leaving None) so build() can reuse it.
            self.overlay = Some(Lod::build(ctx, "life-overlay", px, w, h, MAP_TEX, self.overlay.take()));
            self.overlay_legend = legend;
            self.overlay_key = Some(key);
            self.overlay_at = now;
        }
        // The overlay's full-size level has half the map's texels, so each covers twice the screen pixels.
        self.overlay.as_ref().map(|t| t.pick(texel_px * 2.0))
    }

    /// The polities texture for the political map, recomputed in the background
    /// when borders change (at most about once a second).
    pub fn polities(&mut self, ctx: &egui::Context, world: &World, civ: &Civ, now: f64, texel_px: f32) -> Option<egui::TextureId> {
        if self.water_half.is_empty() || !civ.is_ready() {
            return None;
        }
        // Travel costs and the wiggle depend only on the world.
        if self.costs.as_ref().is_none_or(|c| c.0 != self.version) {
            self.costs = Some((self.version, Arc::new(CostMap::new(world)), Arc::new(worldgen::render::Warp::new(world))));
            self.territory = None;
        }
        // A finished computation: install it.
        if let Some(job) = &self.territory_job
            && let Some((t, px, w, h)) = job.poll() {
                self.territory_job = None;
                self.territory = Some(t);
                self.polity_tex = Some(Lod::build(ctx, "polities", px, w, h, MAP_TEX, self.polity_tex.take()));
            }
        let stale = self.territory.as_ref().is_none_or(|t| t.version != civ.borders);
        if stale && self.territory_job.is_none() && now - self.territory_started > 0.8 {
            // Rust: clone the Arcs (cheap) and the half-size water mask so the background thread owns its inputs.
            let (_, costs, warp) = self.costs.clone().unwrap();
            let seeds = civ.seeds(civ.land_cell());
            let water = self.water_half.clone();
            let s = render::detail_scale(&world.grid);
            let (w, h) = (world.grid.width * s / 2, world.grid.height * s / 2);
            let sp = (s / 2).max(1);
            self.territory_started = now;
            self.territory_job = Some(Job::spawn(move |_| {
                let t = civ::territory::compute(&costs, &seeds);
                let px = civ::render::polities(&costs.grid, &t, &warp, &water, w, h, sp);
                (t, px, w, h)
            }));
        }
        // The texture has half the map's texels, so each covers twice the screen pixels.
        self.polity_tex.as_ref().map(|t| t.pick(texel_px * 2.0))
    }

    /// A civilisation overlay texture (technology, cultures…), redrawn at most twice a second.
    #[allow(clippy::too_many_arguments)]
    pub fn civ_overlay(&mut self, ctx: &egui::Context, world: &World, civ: &Civ, kind: CivOverlay, now: f64, texel_px: f32) -> Option<egui::TextureId> {
        if self.water_half.is_empty() || !civ.is_ready() {
            return None;
        }
        let key = (kind, civ.changes, self.version);
        let same_view = matches!(self.civ_key, Some((k, ..)) if k == kind);
        let due = !same_view || (self.civ_key != Some(key) && now - self.civ_at > 0.5);
        if due || self.civ_tex.is_none() {
            let s = render::detail_scale(&world.grid);
            let (w, h) = (world.grid.width * s / 2, world.grid.height * s / 2);
            let (px, legend) = civ::render::overlay(world, civ, kind, &self.water_half, w, h);
            self.civ_tex = Some(Lod::build(ctx, "civ-overlay", px, w, h, MAP_TEX, self.civ_tex.take()));
            self.civ_legend = legend;
            self.civ_key = Some(key);
            self.civ_at = now;
        }
        self.civ_tex.as_ref().map(|t| t.pick(texel_px * 2.0))
    }

    /// Highlight overlay for the selected feature.
    pub fn selection(&mut self, ctx: &egui::Context, world: &World, sel: u32, texel_px: f32) -> Option<egui::TextureId> {
        // Rust: tuples compare with == element by element, which makes them handy as cache keys.
        let key = (sel, self.version);
        let s = render::detail_scale(&world.grid);
        let (w, h) = (world.grid.width * s, world.grid.height * s);
        if self.water.len() != w * h {
            return None;
        }
        // Rebuild only when the selection or the world changed.
        if self.selection_key != Some(key) || self.selection.is_none() {
            // Each level gets its own outline (averaging a thin outline down would fade it away).
            let mut mask = render::feature_mask(world, sel, &self.water);
            let (mut lw, mut lh) = (w, h);
            let mut levels = Vec::new();
            let mut sizes = Vec::new();
            for l in 0..LOD_LEVELS {
                if l > 0 {
                    mask = render::downsample_mask(&mask, lw, lh);
                    (lw, lh) = (lw / 2, lh / 2);
                }
                // The full-size level gets a one-pixel outline; smaller ones two, so it stays visible zoomed out.
                levels.push(render::highlight(&mask, lw, lh, if l == 0 { 1 } else { 2 }));
                sizes.push([lw, lh]);
            }
            self.selection = Some(Lod::from_levels(ctx, "selection", levels, sizes, MAP_TEX, self.selection.take()));
            self.selection_key = Some(key);
        }
        self.selection.as_ref().map(|t| t.pick(texel_px))
    }
}

/// What's selected among the civilisations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CivSel {
    Polity(u32),
    Settlement(u32),
    Culture(u32),
}

/// Which entries the chronicle window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChronicleFilter {
    Notable,
    All,
    /// Only those about whatever is selected.
    Selected,
}

#[derive(Resource)]
// All game state, stored as a Bevy resource.
pub struct Game {
    pub world: Option<World>,
    /// Life on the world (None while it is being generated).
    pub life: Option<Biosphere>,
    /// Life being generated in the background for a new or older world.
    pub life_job: Option<Job<Biosphere>>,
    pub sim: SimClock,
    pub overlay: Overlay,
    /// The selected species (shown in the side panel instead of a feature).
    pub species_sel: Option<u32>,
    pub species_rename: String,
    /// Species awaiting "really exterminate?" confirmation.
    pub confirm_exterminate: Option<u32>,
    /// Smite only the selected species rather than everything.
    pub smite_selected_only: bool,
    pub bestiary_open: bool,
    pub bestiary_filter: String,
    pub bestiary_extinct: bool,
    /// Where herds were drawn last frame (screen position, radius, species), for clicks and hovering.
    pub herd_hits: Vec<(egui::Pos2, f32, u32)>,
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
    // Rust: Option of a tuple — either None, or Some((generation, job)).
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
    /// The Your People window.
    pub designer: crate::designer::Designer,
    /// The local image AI (started the first time Your People opens).
    pub painter: crate::painter::Painter,
    /// Textures of the living people's portrait and icon.
    pub people_art: Option<crate::designer::PeopleArt>,
    /// The people's civilisations (from the moment they are placed).
    pub civ: Option<Civ>,
    /// The local language model that names things and writes the chronicle.
    pub scribe: crate::scribe::Scribe,
    pub civ_sel: Option<CivSel>,
    pub civ_rename: String,
    /// A civilisation overlay (technology, cultures…) in place of the life overlay.
    pub civ_overlay: Option<CivOverlay>,
    pub chronicle_open: bool,
    /// The progress window (how advanced civilisation is).
    pub progress_open: bool,
    pub chronicle_filter: ChronicleFilter,
    /// Pause when a turning point of history happens.
    pub auto_pause: bool,
    /// Turning points waiting to be shown, and the one on screen.
    pub events: VecDeque<u64>,
    pub event_card: Option<u64>,
    /// Time has been slowed for the first village (done once per world).
    pub slowed: bool,
    /// Where settlements were drawn last frame (screen position, radius, id), for clicks and hovering.
    pub settlement_hits: Vec<(egui::Pos2, f32, u32)>,
}

// A new seed from the current time.
pub fn random_seed() -> u64 {
    // Rust: duration_since returns a Result (Err if the clock is before 1970); map + unwrap_or give a fallback.
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    // Mix, and keep seeds short enough to type comfortably.
    let mut r = worldgen::rng::Rng::new(t);
    r.next_u64() % 1_000_000_000
}

// Rust: implemented by hand rather than derived, because the defaults aren't all zero (random seed, brush size, ...).
impl Default for Game {
    fn default() -> Self {
        // Start with a random seed and default settings, in Select mode, terrain view.
        let params = WorldParams { seed: random_seed(), ..Default::default() };
        Game {
            world: None,
            life: None,
            life_job: None,
            sim: SimClock {
                paused: false,
                speed: 1,
                owed: 0.0,
                anim: 0.0,
                measured: 0.0,
                window_years: 0,
                window_start: 0.0,
            },
            overlay: Overlay::Off,
            species_sel: None,
            species_rename: String::new(),
            confirm_exterminate: None,
            smite_selected_only: false,
            bestiary_open: false,
            bestiary_filter: String::new(),
            bestiary_extinct: false,
            herd_hits: Vec::new(),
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
                // Rust: `seed_text` is set before `params`, because putting params in the struct moves it; after that it can't be read.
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
            designer: Default::default(),
            painter: Default::default(),
            people_art: None,
            civ: None,
            scribe: Default::default(),
            civ_sel: None,
            civ_rename: String::new(),
            civ_overlay: None,
            chronicle_open: false,
            progress_open: false,
            chronicle_filter: ChronicleFilter::Notable,
            auto_pause: true,
            events: VecDeque::new(),
            event_card: None,
            slowed: false,
            settlement_hits: Vec::new(),
        }
    }
}

impl Game {
    // Generate a world on a background thread.
    pub fn start_generation(&mut self, params: WorldParams) {
        // Rust: `move` takes ownership of `params` so the background thread has its own copy.
        self.gen_job = Some(Job::spawn(move |progress| {
            worldgen::generate_with_progress(&params, progress)
        }));
    }

    // Install a new world and reset everything tied to the old one. Without
    // `life` (a new world, or a Milestone 1 save), life is generated in the background.
    pub fn set_world(&mut self, world: World, life: Option<Biosphere>, civ: Option<Civ>) {
        let mut world = world;
        // Saves from before Milestone 4 have no geology yet.
        world.ensure_geology();
        self.files.save_name = default_save_name(&world);
        self.civ = None;
        match life {
            Some(mut b) => {
                // Saves don't store the regional environment; rebuild it from the world.
                b.refresh_env(&world);
                // Civilisation: rebuild what isn't saved, or begin one for a people placed before Milestone 4.
                self.civ = match civ {
                    Some(mut c) => {
                        c.prepare(&world, &b);
                        Some(c)
                    }
                    None => Civ::begin(&world, &mut b),
                };
                self.slowed = self.civ.as_ref().is_some_and(|c| c.settled());
                self.life = Some(b);
                self.life_job = None;
            }
            None => {
                self.life = None;
                // Rust: clone the world so the background thread owns its own copy (`move` hands it over).
                let w = world.clone();
                self.life_job = Some(Job::spawn(move |progress| Biosphere::generate(&w, progress)));
            }
        }
        self.world = Some(world);
        self.species_sel = None;
        self.civ_sel = None;
        self.events.clear();
        self.event_card = None;
        self.layers.territory = None;
        self.layers.territory_job = None;
        self.layers.polity_tex = None;
        self.confirm_exterminate = None;
        // Chosen homelands belonged to the old world; the drawing and portraits are kept.
        self.designer.homes.clear();
        if self.designer.step == crate::designer::Step::Homelands {
            self.designer.step = crate::designer::Step::Nature;
        }
        self.sim.owed = 0.0;
        self.selection = None;
        self.derived_dirty = false;
        self.recompute_job = None;
        self.layers.invalidate_all();
        self.view.needs_fit = true;
    }

    // Show a short message.
    // Rust: a method and a field can share a name (toast) — `self.toast` is the field, `self.toast(..)` the method.
    pub fn toast(&mut self, msg: impl Into<String>, now: f64) {
        self.toast = Some((msg.into(), now));
    }

    // Select a species (clearing any feature selection) and preload its name for renaming.
    pub fn select_species(&mut self, id: Option<u32>) {
        self.species_sel = id;
        self.confirm_exterminate = None;
        if id.is_some() {
            self.selection = None;
            self.civ_sel = None;
        }
        if let (Some(id), Some(b)) = (id, &self.life) {
            self.species_rename = b.species[id as usize].name.clone();
        }
    }

    /// True while something is still being computed that a save would miss.
    pub fn busy(&self) -> bool {
        self.recompute_job.is_some() || self.derived_dirty || self.life_job.is_some()
    }

    // Select a feature and preload its name into the rename box.
    pub fn select(&mut self, id: Option<u32>) {
        self.selection = id;
        if id.is_some() {
            self.species_sel = None;
            self.civ_sel = None;
        }
        // Rust: matching a tuple of Options checks both at once; `&self.world` borrows rather than moves.
        if let (Some(id), Some(w)) = (id, &self.world) {
            self.rename_buf = w.features[id as usize].name.clone();
        }
    }
}

impl Game {
    /// Select a polity, settlement or culture (clearing other selections) and preload its name for renaming.
    pub fn select_civ(&mut self, sel: Option<CivSel>) {
        self.civ_sel = sel;
        if sel.is_some() {
            self.selection = None;
            self.species_sel = None;
        }
        if let (Some(sel), Some(c)) = (sel, &self.civ) {
            // Rust: each arm reads the current name of the selected thing (or an empty string if it's gone).
            self.civ_rename = match sel {
                CivSel::Polity(id) => c.polities.get(id as usize).map(|p| p.name.clone()),
                CivSel::Settlement(id) => c.settlements.get(id as usize).map(|s| s.name.clone()),
                CivSel::Culture(id) => c.cultures.get(id as usize).map(|c| c.name.clone()),
            }
            .unwrap_or_default();
        }
    }

    /// Whether the people have settled, so the world is theirs: no more
    /// terrain editing, and the people can't be smitten.
    pub fn world_settled(&self) -> bool {
        self.civ.as_ref().is_some_and(|c| c.settled())
    }
}

fn default_save_name(world: &World) -> String {
    // Name the save after the biggest continent.
    // Rust: an iterator chain: filter keeps land, max_by_key picks the biggest (an Option), map gets its name, and unwrap_or_else supplies a fallback name if there's no land.
    world
        .features
        .iter()
        .filter(|f| !f.kind.is_water())
        .max_by_key(|f| f.cells)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| format!("world-{}", world.params.seed))
}
