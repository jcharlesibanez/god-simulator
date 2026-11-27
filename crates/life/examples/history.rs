//! Runs a world's life without a window and prints how it develops.
//! `cargo run --release -p life --example history -- <seed> <size> <years>`

use life::{Biosphere, Diet};
use std::time::Instant;
use worldgen::{WorldParams, WorldSize};

fn main() {
    // Rust: skip(1) drops the program name; `nth(0)` etc. would also work, but collecting into a Vec is simplest.
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Rust: `args.first()` is an Option<&String>; and_then + parse().ok() turns it into Option<u64>, unwrap_or supplies a default.
    let seed = args.first().and_then(|s| s.parse().ok()).unwrap_or(1);
    let size = match args.get(1).map(String::as_str) {
        Some("small") => WorldSize::Small,
        Some("large") => WorldSize::Large,
        _ => WorldSize::Medium,
    };
    let years: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let world = worldgen::generate(&WorldParams { seed, size, ..Default::default() });
    let t0 = Instant::now();
    // `raw` as a fourth argument starts from the founders, with no prehistory.
    let pre = if args.get(3).is_some_and(|a| a == "raw") { 0 } else { life::genesis::PREHISTORY_YEARS };
    let mut b = life::genesis::genesis_with(&world, pre, &mut |_, _| {});
    println!("genesis + prehistory: {:.2}s", t0.elapsed().as_secs_f64());
    report(&b, 0.0);
    let mut spent = 0.0;
    // Report every 100 years, or every 10 for short runs.
    let every = if years <= 200 { 10 } else { 100 };
    for y in 1..=years {
        let t = Instant::now();
        b.tick();
        spent += t.elapsed().as_secs_f64();
        if y % every == 0 {
            report(&b, spent / every as f64 * 1000.0);
            spent = 0.0;
        }
    }
    // The ten most numerous species at the end.
    let mut v: Vec<_> = b.living().collect();
    v.sort_by(|a, c| c.total.total_cmp(&a.total));
    for s in v.iter().take(10) {
        let t = &s.traits;
        println!(
            "  {:<28} {:<22} {:>9.2} kg {:<9} fly={} range={:>4} heads≈{:.2e}",
            s.name,
            s.scientific(),
            t.mass_kg,
            t.diet().label(),
            t.flight,
            s.range,
            b.head_count(s)
        );
    }
}

fn report(b: &Biosphere, ms: f64) {
    let count = |d: Diet| b.living().filter(|s| s.traits.diet() == d).count();
    let fliers = b.living().filter(|s| s.traits.flight).count();
    let born = b.species.iter().filter(|s| s.parent.is_some()).count();
    let dead = b.species.iter().filter(|s| !s.is_alive()).count();
    let cap: f32 = b.env.capacity.iter().sum();
    let plants: f32 = b.plants.iter().sum();
    println!(
        "year {:>5}: {:>3} alive (herb {:>3} omni {:>3} carn {:>3}, fliers {:>3}) | {:>4} born {:>4} extinct | plants {:>3.0}% | {:.2} ms/yr",
        b.year,
        b.living().count(),
        count(Diet::Herbivore),
        count(Diet::Omnivore),
        count(Diet::Carnivore),
        fliers,
        born,
        dead,
        plants / cap * 100.0,
        ms
    );
}
