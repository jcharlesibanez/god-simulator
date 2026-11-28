# God Simulator

A local god game: generate (or sculpt) a planet, name its oceans and continents,
watch animal life evolve on it, draw an intelligent species, and watch it build
civilisations of its own. See `CLAUDE.md` for the full vision.

## Status: Milestone 4, civilisations

### Civilisations (Milestone 4)

- From the moment you place your people, they live as **cultures**: each group cut off from
  the others is its own people with its own invented **language** (names of its towns and
  realms sound alike), its own ways (restless or settled, warlike or peaceable, curious or
  traditional) and its own knowledge. Groups that lose touch with their kin, across the sea
  or just very far away, drift into new cultures with daughter languages.
- **Geology**: every world has its own catalogue of rocks, clays, ores, fuels, salts, sands,
  earths and gems, none with a real-world name. Each is a bundle of physical properties
  (hardness, keenness of edge, malleability, melting point, whether heat frees a metal from
  it, whether it floats, burns, binds, preserves, melts to glass…). Ores and other key
  deposits belong to particular stretches of crust, so continents differ. Each landmass
  grows its own woods, fibres, food plants and herbs, and the animals are the species that
  evolved there.
- **Technology emerges, with no tech tree.** A culture invents by applying a technique
  (knapping, firing clay, sowing, taming, smelting, sails, writing, engines… 58 in all) to
  the materials it can actually reach, to answer the need pressing on it hardest (hunger,
  cold, drought, war, order, sickness…). Effects come from the materials: a keener stone
  makes better blades, a wood that floats makes rafts, a docile strong beast pulls ploughs,
  a metal that melts at 300 °C is cast long before one that melts at 1,500 °C. Smelting
  needs a fire hot enough for an ore they have, not "the Bronze Age". Isolated cultures
  with different land invent different things in different orders.
- **Rival routes, so peoples end up in different places.** Many needs have more than one
  answer, each gated by the land: smelted metal or hard-fired ceramics; framed ships or
  outrigger voyaging canoes; writing or knotted cords; printing or signal towers and
  messenger birds; mills, clockwork or bred draught beasts; wheels or sledges; ploughs or
  terraces; balloons long before engines; electricity from engines or from galvanic cells.
  Rivals fill one slot (a second route is only worth taking up if it's better), and a people
  invested in one route resists the others: hard if it's traditional, lightly if it's
  curious. So isolated peoples become different civilisations, not the same one at
  different speeds.
- **Ideas spread choosily, and are often remade.** Neighbours and trading partners pass on
  ideas more readily when curious, alike in tongue and at peace (at war, only crafts of war
  spread), and only ideas they need and have the groundwork for. Curious peoples copy
  designs exactly when they can get the materials; traditional ones mostly take the idea
  and rebuild it from their own ("Hearing of the Mbeez and their clockwork, the Uameez made
  their own…").
- **Knowledge can be lost.** Peoples too few and too cut off to keep a hard craft alive let
  it fade; a people fallen far below its peak can lose crafts in the turmoil; and when a
  people's main state falls to foreigners, learning the conquerors don't share can go with
  it. A lost craft takes with it whatever rested on it alone.
- **Food comes from what is really there**: wild plants and game from the life simulation
  (overhunting and overgrazing are felt), fish along coasts and rivers, and the crops and
  beasts a culture has domesticated, in climates those crops and beasts like. People grow
  toward what the land feeds and move on when crowded, across the sea once their boats reach.
  Their farmland pushes wild plants back, and wildlife feels them.
- **Settlements** rise where food is reliable: villages grow into towns, cities, great
  cities, as surplus, transport, records, power and building allow.
- **Polities** form around them, take in the land they can rule from their capital,
  break apart, unite, trade and go to war. The **political map** shows them in atlas style
  (soft tints, a stronger band inside each border, ink border lines that follow ridges and
  great rivers) with their names curved through their land, and capitals marked with a star.
- **The chronicle** (`H`) records it all. A **local language model** (the "scribe": Ollama
  running Qwen3 8B on your GPU) names cultures, realms, towns, the materials each culture
  uses (in its own tongue) and every invention, and writes notable events as prose. The
  simulation never waits for it: everything has a procedural name at once, which the
  scribe's answers replace. Names you choose are never replaced.
- **Progress** (`G`) shows how advanced civilisation is. Each culture's knowledge is read off
  ten ladders: by sea, by air, over land, tools and metal, food, building, knowledge,
  power, medicine and war (e.g. rafts → coastal boats → sailing ships → ocean-going ships
  → engine ships). The window answers yes/no questions ("Can anyone cross the open
  ocean? Fly? Run engines?") with who can, compares every people side by side, lists the
  world's firsts, and keeps a **century report** written every hundred years (also in the
  chronicle). Each culture's panel has a plain-language summary and where it stands on
  each ladder (hover a rung for distances, fire heat, crops, beasts and metals).
- **Inspector**: click a polity on the political map (or any town) to see its people, land,
  towns, wars and trade, the culture's inventions with their descriptions, what they can do,
  and its history. Cultures and towns have panels too. Rename polities, towns, cultures and
  inventions there.
- **Map modes**: Technology (how much each culture knows), Cultures, Population, and
  "Who knows…" any technique, in the overlay menu.
- **Time**: when the first village appears, time slows to the pace of history (5 years/s).
  At turning points (the first city, the first war, the first of a great invention anywhere)
  time pauses and a card tells you what happened; untick "Pause at turning points" to let
  history run.
- **Watch only**: once your people build their first village the world is theirs. Terrain
  editing stops, and smiting no longer touches them (animals can still be smitten). Before
  that, the smite brush strikes their bands too.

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
`Space` = pause · `B` = bestiary · `P` = Your People · `H` = chronicle · `G` = progress · `Ctrl+Z` = undo a stroke ·
`Esc` = deselect · `?` button = help.

### The scribe (local language model)

Names and prose come from a private copy of [Ollama](https://ollama.com) in `sidecar/ollama/`
(nothing is installed system-wide). Set it up once (about 1.7 GB for Ollama and 5 GB for the
model):

```sh
sidecar/setup_llm.sh            # or: sidecar/setup_llm.sh <other-model>
```

The game starts it by itself once your people have something to name, on `127.0.0.1:11435`
(so it never disturbs a system-wide Ollama), stops the painter first so the two don't
share the GPU's memory, and shuts it down when the game closes. Its log is
`sidecar/ollama/scribe.log`. `GOD_SIM_LLM_MODEL` picks another model and `GOD_SIM_LLM_PORT`
another port. Without it, history keeps its procedural names.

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
cargo test -p worldgen -p life -p civ --release                   # generation, life and civilisation tests
cargo run --release -p worldgen --example preview -- 7 medium .   # PNG previews (whole map + full-detail crop), no window
cargo run --release -p life --example history -- 7 medium 1000   # run life headless, print a summary every century
cargo run --release -p civ --example history -- 7 6000           # run civilisation headless: summaries, firsts, chronicle, inventions
cargo run --release -p game -- --demo --screenshot shot.png       # scripted edit + screenshot, then exit
# more screenshot helpers: --years N (fast-forward), --overlay vegetation|biodiversity|range,
#                          --closeup (zoom to the richest region), --pick-species, --bestiary,
#                          --people-demo draw|portrait|nature|homelands|placed (Your People, scripted)
#                          --history N (after placing, run N years), --live S (then run S seconds normally),
#                          --select-polity, --select-culture, --chronicle, --progress, --civ-overlay technology|cultures|population, --no-pause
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
- `crates/civ`: the engine-independent, deterministic civilisation simulation: the land
  survey (`land`), materials (`materials`, with geology from `worldgen::geology`),
  techniques, rival routes and inventions (`tech`), cultures, needs, invention, adaptation
  and drift (`culture`), choosy diffusion, rebuilt ideas and forgetting (`spread`), invented
  languages (`language`), food, growth and migration (`pop`),
  settlements (`settle`), polities, war and trade (`polity`), the chronicle (`chronicle`),
  progress ladders, summaries and century reports (`progress`),
  requests for the language model (`asks`), territory at map resolution (`territory`),
  overlays (`render`) and save files (`save`, version 3).
- `crates/game`: the Bevy app. Typefaces live in `crates/game/assets/fonts` and are compiled
  into the executable. The map is drawn through egui as a `Repeat`-wrapped texture
  (that's what makes the east–west wrap work). Generation and recomputes run on background
  threads. Your People lives in `designer` (the window), `sketch` (strokes, PNGs, the
  cut-out) and `painter` (starting and calling the sidecar). Civilisation's panels are in
  `civ_ui`, and `scribe` starts and calls the language model.
- `sidecar/`: the painter (`painter.py`), model downloads (`fetch_models.py`), `setup.sh`
  and a smoke test (Python, managed by uv), and `setup_llm.sh` for the scribe. Their
  environments and models aren't in git.

## Roadmap

1. ✅ World + map modes
2. ✅ Animals: evolving species per landmass, population dynamics, herds, overlays, smiting
3. ✅ Draw your species: an in-game sketch is painted by a local image model (Python sidecar:
   diffusers + SD 1.5 + ControlNet Scribble) and placed on one or more homelands
4. ✅ Civilisations: cultures and languages, technology from local materials and needs (no
   tech tree), settlements, polities with borders, war and trade, a chronicle, and names and
   prose from a local LLM (Ollama + Qwen3 8B)
5. Time controls, performance, polish

## Credits

- Image models (downloaded by `sidecar/setup.sh`, not distributed here):
  [Stable Diffusion 1.5](https://huggingface.co/stable-diffusion-v1-5/stable-diffusion-v1-5) and
  [DreamShaper 8](https://huggingface.co/Lykon/dreamshaper-8) (CreativeML OpenRAIL-M),
  [ControlNet 1.1 Scribble](https://huggingface.co/lllyasviel/control_v11p_sd15_scribble) (OpenRAIL).
- Language model (downloaded by `sidecar/setup_llm.sh`, not distributed here):
  [Qwen3 8B](https://huggingface.co/Qwen/Qwen3-8B) (Apache 2.0), served by
  [Ollama](https://github.com/ollama/ollama) (MIT).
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
19. `crates/worldgen/src/geology.rs`: `Default` with struct update syntax, `std::array::from_fn`, parallel maps
20. `crates/civ/src/language.rs`, `materials.rs`: string building, `HashMap` lookups keyed by an enum
21. `crates/civ/src/tech.rs`: big `match`es on tuples, `#[repr]` enums as indices, bit sets
22. `crates/civ/src/lib.rs`, `culture.rs`, `pop.rs`, `settle.rs`, `polity.rs`: one big struct
    split across files with `impl` blocks, `BTreeMap` for determinism, `std::mem::take`
23. `crates/civ/src/territory.rs`, `render.rs`: Dijkstra with `BinaryHeap` + `Reverse`, `Arc` for shared inputs
24. `crates/civ/src/asks.rs`, `crates/game/src/scribe.rs`: `write!` into Strings, JSON with serde_json,
    process groups

## License

God Simulator is licensed under the GNU Affero General Public License v3.0 or later. See [LICENSE](LICENSE).
