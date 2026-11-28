# God Simulator

A local god game: generate (or sculpt) a planet, name its oceans and continents,
watch animal life evolve on it, and, in later phases, watch an intelligent species
of your own design develop on its own. See `CLAUDE.md` for the full vision.

## Status: Milestone 3, your people

### Your People (Milestone 3)

- **Draw** your intelligent species on a paper canvas (pen sizes, eraser, undo/redo) and
  describe them in a few words.
- A **local image AI** paints four naturalist field-guide portraits from your lines
  (Stable Diffusion 1.5 via DreamShaper 8 + ControlNet Scribble, on your GPU; about
  15 seconds for four on an RTX 5060). Pick one, paint more, or set how closely it should
  **follow your lines**. Without the AI, your sketch itself becomes the portrait.
- The chosen creature is **cut out of its paper** automatically and becomes their map icon.
- Set their **nature**: name, body mass, diet, favourite climate, hardiness, habitat, band
  size, temperament, even wings.
- Choose **homelands**: click as many places as you like, on any continents. The panel says
  how welcoming each land is and can suit them to the lands you picked.
- They then live in the world as **forager bands**: they eat, spread and adapt like any
  species, but forage better and are hard prey (tools, fire, numbers). They **never split
  into new species**, so bands cut off on different continents stay one people, ready to
  become separate cultures in Milestone 4. Their portrait, sketch and description are
  saved with the world.

### Life (Milestone 2)

- Every continent and island gets its own **founding species** (grazers, browsers, hunters,
  omnivores, birds) adapted to spots on that landmass, so separate continents start with
  unrelated fauna. A few centuries of prehistory run before you see the world.
- **Ecology** on a 128 × 64 grid of regions: plants regrow toward what the climate allows;
  herbivores graze (open-country grazers, forest browsers and small foragers split the
  food); predators hunt animals of a suitable size; populations grow when well fed in a
  climate that suits them, and spread to neighbouring regions. Walkers need land; birds
  can hop short stretches of sea.
- **Evolution**: species drift toward the conditions they live in. Populations cut off
  from the rest of their species (on islands, across straits you sculpt) and populations
  stretched across very different climates split into **new species**, with new names,
  traits and colours. Others die out.
- **Herds and flocks** wander the map when you zoom in. Hover over one to see its name;
  click it to open the species panel (traits, population, range, ancestry, rename).
- **Life overlays** on either map mode: vegetation, biodiversity, or the selected
  species' range.
- **Bestiary**: every living (and extinct) species, plus a history of speciations and
  extinctions.
- **God powers**: rename species, **smite** animals with a brush (all of them, or just the
  selected species), or exterminate a species outright.
- **Time**: pause, or run at 1×, 5×, 25× or 100× years per second.

### World (Milestone 1)

- Procedural planets: tectonic plates → mountain ranges, ocean trenches, island arcs;
  temperature by latitude and altitude; moisture carried by prevailing winds (with rain
  shadows); priority-flood hydrology → lakes and river networks; Whittaker biomes.
- **Terrain map** (from-space look: biomes, relief shading, ocean depth with glowing
  shallows, sea ice) and **political map** in atlas style (beige parchment land, ink
  coastlines, water-lining along coasts, a 15° graticule; polities come in Phase 4).
- Maps are drawn at 2–4 pixels per grid cell with smooth, natural coastlines; rivers are
  vector lines that widen downstream and stay crisp at any zoom.
- Names curve along the shape of each ocean, sea, lake and landmass, lettered in Roman
  capitals (Cinzel) for oceans and continents and EB Garamond for the rest (italic for water).
- The map wraps east–west. Pan and zoom freely.
- Click any ocean, sea, lake, continent or island to **rename** it. The **Atlas** lists them all.
- **Sculpt**: raise or lower land with a brush. Climate, rivers and features recompute in the
  background, and names you've given are kept.
- **Save / load**: files go in `~/.local/share/god-simulator/saves/`. Saves include life;
  Milestone 1 saves still load, and get fresh life generated for them.

## Running

Requires Rust (stable, via [rustup](https://rustup.rs)). On Linux, Bevy needs
`libudev-dev libwayland-dev libxkbcommon-dev pkg-config` (audio is disabled, so
ALSA isn't needed).

```sh
cargo run --release -p game                  # starts with a random world
cargo run --release -p game -- --seed 42 --size large --political
cargo run --release -p game -- --load ~/.local/share/god-simulator/saves/Foo.gsw
```

Controls: scroll = zoom · right/middle drag (or left drag in Select) = pan · WASD/arrows = pan ·
`1`/`2` = terrain/political · `L` = cycle life overlay · `Q`/`E`/`R`/`T` = select/raise/lower/smite ·
`Space` = pause · `B` = bestiary · `P` = Your People · `Ctrl+Z` = undo a stroke · `Esc` = deselect ·
`?` button = help.

### The painter (local image AI)

Your People's portraits come from a small Python server in `sidecar/` that the game starts
by itself and talks to over `127.0.0.1` only. Set it up once (installs
[uv](https://docs.astral.sh/uv/) if needed, PyTorch with CUDA 12.8 and diffusers, and
downloads about 5 GB of models into `sidecar/models/`):

```sh
sidecar/setup.sh --all        # or without --all for just the default model (~2.7 GB)
```

It needs an NVIDIA GPU with 6 GB or more (it falls back to the CPU, very slowly). If it
isn't set up, the game still works: your sketch becomes the portrait. Its log is
`sidecar/painter.log`. `GOD_SIM_PAINTER_BASE=sd15` switches to plain Stable Diffusion 1.5;
`GOD_SIM_SIDECAR` and `GOD_SIM_PAINTER_PORT` override where it lives and which port it uses.

## Development

```sh
cargo test -p worldgen -p life --release                          # generation and life tests
cargo run --release -p worldgen --example preview -- 7 medium .   # PNG previews (whole map + full-detail crop), no window
cargo run --release -p life --example history -- 7 medium 1000   # run life headless, print a summary every century
cargo run --release -p game -- --demo --screenshot shot.png       # scripted edit + screenshot, then exit
# more screenshot helpers: --years N (fast-forward), --overlay vegetation|biodiversity|range,
#                          --closeup (zoom to the richest region), --pick-species, --bestiary,
#                          --people-demo draw|portrait|nature|homelands|placed (Your People, scripted)
uv run --project sidecar python sidecar/smoke_test.py OUT_DIR   # painter alone: sketch in, portraits out
```

Layout:

- `crates/worldgen`: the engine-independent, deterministic world model and generation pipeline
  (`terrain`, `climate`, `hydrology`, `biome`, `features`), the renderer for both map modes
  (`render`), river polylines (`rivers`), curved label paths (`labels`), and save files.
  Same seed + parameters → same world.
- `crates/life`: the engine-independent, deterministic life simulation: the region grid
  (`env`), species and traits (`species`, `naming`), founders (`genesis`), yearly ecology
  (`dynamics`), speciation (`evolution`), the player's people (`people`), overlays (`render`)
  and save files (`save`).
- `crates/game`: the Bevy app. Typefaces live in `crates/game/assets/fonts` and are compiled
  into the executable. The map is drawn through egui as a `Repeat`-wrapped texture
  (that's what makes the east–west wrap work). Generation and recomputes run on background
  threads. Your People lives in `designer` (the window), `sketch` (strokes, PNGs, the
  cut-out) and `painter` (starting and calling the sidecar).
- `sidecar/`: the painter (`painter.py`), model downloads (`fetch_models.py`), `setup.sh`
  and a smoke test. Python, managed by uv; its environment and models aren't in git.

## Roadmap

1. ✅ World + map modes
2. ✅ Animals: evolving species per landmass, population dynamics, herds, overlays, smiting
3. ✅ Draw your species: an in-game sketch is painted by a local image model (Python sidecar:
   diffusers + SD 1.5 + ControlNet Scribble) and placed on one or more homelands
4. Civilisations: a rule-based sim where technology emerges from local materials and needs
   (no fixed tech tree), polities on the political map, and names/descriptions from a local
   LLM (Ollama)
5. Time controls, history log, performance, polish

## Credits

- Image models (downloaded by `sidecar/setup.sh`, not distributed here):
  [Stable Diffusion 1.5](https://huggingface.co/stable-diffusion-v1-5/stable-diffusion-v1-5) and
  [DreamShaper 8](https://huggingface.co/Lykon/dreamshaper-8) (CreativeML OpenRAIL-M),
  [ControlNet 1.1 Scribble](https://huggingface.co/lllyasviel/control_v11p_sd15_scribble) (OpenRAIL).
- [Cinzel](https://github.com/NDISCOVER/Cinzel) and [EB Garamond](https://github.com/octaviopardo/EBGaramond12),
  under the SIL Open Font License 1.1 (licence texts beside the font files).

## Learning Rust from this code

Comments starting with `// Rust:` explain the language feature used on the next line.
Each concept is explained in full the first time it shows up in a file. A good reading order,
from simplest to most involved:

1. `crates/worldgen/src/rng.rs`: structs, `impl`, methods, `mut`, integer types
2. `crates/worldgen/src/grid.rs`: slices, `Vec`, closures, `Option`, `while let`, tests
3. `crates/worldgen/src/noise.rs`: iterators, `collect`, ownership of fields
4. `crates/worldgen/src/lib.rs`: modules, enums, `match`, traits, `?`, moves and clones
5. `crates/worldgen/src/save.rs`: `Result`, error enums, `From`, `?` conversions
6. `crates/worldgen/src/hydrology.rs`: implementing traits by hand (`Ord`), `BinaryHeap`
7. `crates/worldgen/src/terrain.rs`, `climate.rs`: parallelism with rayon
8. `crates/worldgen/src/features.rs`: `HashMap`/`HashSet`, the entry API, borrowing
9. `crates/worldgen/src/labels.rs`, `rivers.rs`: geometry, `filter_map`, `windows`, nested fns
10. `crates/worldgen/src/render.rs`: generics with trait bounds, operator traits (`Add`, `Mul`), `rayon::join`
11. `crates/life/src/env.rs`, `species.rs`: bit flags, `impl FnMut` callbacks, `#[serde(skip)]`/`default`
12. `crates/life/src/dynamics.rs`: splitting borrows of one struct, `par_chunks_mut`, nested `zip`
13. `crates/life/src/evolution.rs`, `genesis.rs`: `BTreeMap` for determinism, BFS with `VecDeque`
14. `crates/life/src/people.rs`: `Box`, implementing `Display` for an error, `fold`, `#[serde(with)]`
15. `crates/game/src/jobs.rs`: threads, `Arc`, `Mutex`, `Send`, `'static`
16. `crates/game/src/sketch.rs`: byte buffers, `windows`, `chunks_exact`, flood fills, `bool::then`
17. `crates/game/src/painter.rs`: child processes, HTTP with serde, `Drop`, `env!`
18. `crates/game/src/main.rs`, `state.rs`, `fonts.rs`, `map_view.rs`, `herds.rs`, `designer.rs`, `ui.rs`:
    Bevy systems, egui, field borrows and destructuring `&mut` structs
