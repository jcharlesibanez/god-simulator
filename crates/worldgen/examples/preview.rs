//! Writes PNG previews of a generated world, for tuning without the game.
//! Usage: cargo run --release -p worldgen --example preview -- [seed] [small|medium|large] [out_dir]

use std::time::Instant;
use worldgen::render::{MapMode, render};
use worldgen::{WorldParams, WorldSize};

// Rust: examples/ holds small extra programs, run with `cargo run --example name`. main() is the entry point.
fn main() {
    // Rust: command-line arguments; args[0] is the program itself.
    let args: Vec<String> = std::env::args().collect();
    // Command-line args: seed (default 1), size (default medium), output folder (default current).
    // Rust: chain Options — get() → Some(&String), and_then(parse().ok()) → Some(u64) if it's a valid number, unwrap_or(1) supplies the fallback.
    let seed = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    // Rust: map(String::as_str) converts Option<&String> to Option<&str> so we can match against string literals.
    let size = match args.get(2).map(String::as_str) {
        Some("small") => WorldSize::Small,
        Some("large") => WorldSize::Large,
        _ => WorldSize::Medium,
    };
    let out = std::path::PathBuf::from(args.get(3).cloned().unwrap_or_else(|| ".".into()));
    // Generate and time it.
    let t = Instant::now();
    let world = worldgen::generate(&WorldParams { seed, size, ..Default::default() });
    // Rust: println! prints a line; {:?} uses Debug formatting and {:.2?} rounds it to 2 decimals.
    println!("generated seed {seed} {:?} in {:.2?}", size, t.elapsed());
    println!("water fraction {:.3}, {} features", world.water_fraction(), world.features.len());
    // List the 14 largest features (ignoring tiny ones).
    let mut fs: Vec<_> = world.features.iter().filter(|f| f.cells > 200).collect();
    // Rust: Reverse wraps a key to flip the sort order (biggest first).
    fs.sort_by_key(|f| std::cmp::Reverse(f.cells));
    for f in fs.iter().take(14) {
        println!("  {:9} {:24} {:>12.0} km²", f.kind.label(), f.name, f.area_km2);
    }
    // Count river cells and lakes as a quick sanity check.
    let rivers = (0..world.grid.len()).filter(|&i| world.is_river(i)).count();
    let lakes = world.features.iter().filter(|f| f.kind == worldgen::FeatureKind::Lake).count();
    println!("river cells {rivers}, lakes {lakes}");
    // Render each map mode and write it as a PNG.
    for (mode, name) in [(MapMode::Terrain, "terrain"), (MapMode::Political, "political")] {
        let px = render(&world, mode);
        let path = out.join(format!("world_{seed}_{name}.png"));
        // Rust: unwrap() is acceptable in a dev tool: if the file can't be created, crashing with the error is fine.
        let f = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), world.grid.width as u32, world.grid.height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(&px).unwrap();
        println!("wrote {}", path.display());
    }
}
