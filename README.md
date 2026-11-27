# God Simulator

A local god game: generate (or sculpt) a planet, name its oceans and continents,
and, in later phases, watch life and an intelligent species of your own design
develop on their own. See `CLAUDE.md` for the full vision.

## Status: Milestone 1, world + map modes

- Procedural planets: tectonic plates → mountain ranges, ocean trenches, island arcs;
  temperature by latitude and altitude; moisture carried by prevailing winds (with rain
  shadows); priority-flood hydrology → lakes and river networks; Whittaker biomes.
- **Terrain map** (from-space look: biomes, relief shading, ocean depth, sea ice) and
  **political map** (beige land, flat water; polities come in Phase 4).
- The map wraps east–west. Pan and zoom freely.
- Click any ocean, sea, lake, continent or island to **rename** it. The **Atlas** lists them all.
- **Sculpt**: raise or lower land with a brush. Climate, rivers and features recompute in the
  background, and names you've given are kept.
- **Save / load**: files go in `~/.local/share/god-simulator/saves/`.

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
`1`/`2` = terrain/political · `Q`/`E`/`R` = select/raise/lower · `Esc` = deselect · `?` button = help.

## Development

```sh
cargo test -p worldgen --release                                  # generation tests
cargo run --release -p worldgen --example preview -- 7 medium .   # PNG previews, no window
cargo run --release -p game -- --demo --screenshot shot.png       # scripted edit + screenshot, then exit
```

Layout:

- `crates/worldgen`: the engine-independent, deterministic world model and generation pipeline
  (`terrain`, `climate`, `hydrology`, `biome`, `features`), the renderer for both map modes,
  and save files. Same seed + parameters → same world.
- `crates/game`: the Bevy app. The map is drawn through egui as a `Repeat`-wrapped texture
  (that's what makes the east–west wrap work). Generation and recomputes run on background
  threads.

## Roadmap

1. ✅ World + map modes
2. Animals: procedural species per biome, population dynamics, fauna overlay
3. Draw your species: an in-game sketch is polished by a local image model (Python sidecar:
   diffusers + SD 1.5 + ControlNet Scribble)
4. Civilisations: a rule-based sim where technology emerges from local materials and needs
   (no fixed tech tree), polities on the political map, and names/descriptions from a local
   LLM (Ollama)
5. Time controls, history log, performance, polish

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
9. `crates/game/src/jobs.rs`: threads, `Arc`, `Mutex`, `Send`, `'static`
10. `crates/game/src/main.rs`, `state.rs`, `map_view.rs`, `ui.rs`: Bevy systems, egui, field borrows
