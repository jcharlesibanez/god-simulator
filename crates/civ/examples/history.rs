//! Runs a world's history without the game, printing what happens. For tuning:
//!
//!   cargo run --release -p civ --example history -- [seed] [years] [size] [homelands]
//!
//! It generates a world and its life, places a people on the most fertile
//! spot of the biggest landmasses, and prints a summary every 250 years.

use civ::{Civ, Kind};
use life::Biosphere;
use std::collections::BTreeMap;
use worldgen::{WorldParams, WorldSize};

fn main() {
    // Rust: `std::env::args()` yields the command-line arguments; `nth(k)` takes the k-th (0 is the program).
    let arg = |k: usize| std::env::args().nth(k);
    let seed: u64 = arg(1).and_then(|s| s.parse().ok()).unwrap_or(7);
    let years: u64 = arg(2).and_then(|s| s.parse().ok()).unwrap_or(3000);
    let size = match arg(3).as_deref() {
        Some("medium") => WorldSize::Medium,
        _ => WorldSize::Small,
    };
    let homes_n: usize = arg(4).and_then(|s| s.parse().ok()).unwrap_or(2);
    let t0 = std::time::Instant::now();
    let world = worldgen::generate(&WorldParams { seed, size, ..Default::default() });
    let mut life = Biosphere::generate(&world, &mut |_, _| {});
    println!("world + life in {:.1}s; {} minerals", t0.elapsed().as_secs_f32(), world.geology.minerals.len());
    for (k, m) in world.geology.minerals.iter().enumerate() {
        let cells = world.geology.deposit.iter().filter(|&&d| d as usize == k).count() + world.geology.bedrock.iter().filter(|&&d| d as usize == k).count();
        println!("  mineral {k:2}: {:>7} cells  {}", cells, civ::materials::describe(&m.props, Some(m.setting), None));
    }
    // Homelands: the most fertile region of each of the biggest landmasses.
    let mut by_land: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for r in 0..life::env::COUNT {
        if life.env.capacity[r] > 0.0 && life.env.landmass[r] != worldgen::NO_FEATURE {
            by_land.entry(life.env.landmass[r]).or_default().push(r);
        }
    }
    let mut lands: Vec<Vec<usize>> = by_land.into_values().collect();
    lands.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let homes: Vec<usize> = lands
        .iter()
        .take(homes_n)
        .filter_map(|v| v.iter().copied().max_by(|&x, &y| life.env.capacity[x].total_cmp(&life.env.capacity[y])))
        .collect();
    let mut traits = life::people::suggested_traits(&life.env, &homes);
    life::people::suit_to(&life.env, &homes, &mut traits);
    life.bring_forth("Folk", traits, life::People::default(), &homes).expect("placing the people");
    let mut civ = Civ::begin(&world, &mut life).expect("civ");
    println!("{} cultures at the start; pop {:.0}", civ.cultures.len(), civ.total_pop());
    let t1 = std::time::Instant::now();
    let mut civ_time = 0.0f64;
    for y in 1..=years {
        life.tick();
        let tc = std::time::Instant::now();
        civ.tick(&world, &mut life);
        civ_time += tc.elapsed().as_secs_f64();
        if y % 250 == 0 || y == years {
            summary(&civ, y, &life);
        }
    }
    println!(
        "\n{years} years in {:.1}s ({:.2} ms/yr for civ, {:.2} ms/yr total)",
        t1.elapsed().as_secs_f32(),
        civ_time * 1000.0 / years as f64,
        t1.elapsed().as_secs_f64() * 1000.0 / years as f64
    );
    println!("\n--- Firsts ---");
    let mut firsts: Vec<String> = Vec::new();
    for t in civ::Technique::ALL {
        if let Some(i) = civ.inventions.iter().find(|i| i.technique == t) {
            firsts.push(format!("{} {}", i.year - civ.begun, t.name()));
        }
    }
    // Rust: sort the "year name" strings by their numeric year.
    firsts.sort_by_key(|f| f.split(' ').next().and_then(|y| y.parse::<u64>().ok()).unwrap_or(0));
    println!("{}", firsts.join("; "));
    let first_city = civ.chronicle.iter().find(|e| matches!(e.kind, civ::EntryKind::Grew { kind: Kind::City, .. })).map(|e| e.year - civ.begun);
    let first_village = civ.settlements.first().map(|s| s.founded - civ.begun);
    println!("first village {first_village:?}, first city {first_city:?}");
    println!("\n--- Chronicle (notable) ---");
    for e in civ.chronicle.iter().filter(|e| e.importance >= 1) {
        println!("{:>6}: {}", e.year - civ.begun, civ.entry_text(e));
    }
    println!("\n--- Inventions by culture ---");
    let verbose = std::env::var("VERBOSE").is_ok();
    for c in civ.living_cultures() {
        let k = c.climate();
        println!("{} (pop {:.0}, {} regions; suited to {:.1}°, moisture {:.2}, cover {:.2}):", c.name, c.pop, c.regions, k.temp_opt, k.moist_opt, k.forest);
        let techs: Vec<&str> = civ::Technique::ALL.iter().filter(|&&t| c.know.knows(t)).map(|t| t.name()).collect();
        println!("   knows: {}", techs.join(", "));
        for &i in c.know.inventions.iter().filter(|_| verbose) {
            let inv = &civ.inventions[i as usize];
            let own = if inv.culture == c.id { "" } else { " (learned)" };
            println!("   {:>5} {:<16} {}{}", inv.year - civ.begun, inv.technique.name(), inv.name, own);
        }
        let caps: Vec<String> = civ::Cap::ALL.iter().map(|&k| format!("{}={:.2}", k.label(), c.know.caps.get(k))).collect();
        println!("   caps: {}", caps.join(" "));
    }
    println!("\n--- Progress ---\n{}\n", civ.world_summary());
    for c in civ.living_cultures().take(4) {
        println!("{}\n", civ.culture_summary(c.id));
    }
    for m in &civ.milestones {
        println!("{:>6}: first {:<14} {:<20} {}", m.year - civ.begun, m.track.label(), m.track.rungs()[m.level as usize], civ.cultures[m.culture as usize].name);
    }
    println!("asks waiting: {}", civ.asks_waiting());
}

fn summary(civ: &Civ, y: u64, life: &Biosphere) {
    let mut kinds = [0usize; 5];
    for s in civ.living_settlements() {
        kinds[s.kind() as usize] += 1;
    }
    let polities = civ.living_polities().count();
    let wars = civ.wars.iter().filter(|w| w.ended.is_none()).count();
    let cultures = civ.living_cultures().count();
    let regions = civ.pop.iter().filter(|&&p| p > 0.0).count();
    let biggest = civ.living_settlements().max_by(|a, b| a.pop.total_cmp(&b.pop)).map(|s| format!("{} {:.0}", s.name, s.pop)).unwrap_or_default();
    let game_mean: f32 = (0..life::env::COUNT).filter(|&r| civ.pop[r] > 0.0).map(|r| civ.game[r]).sum::<f32>() / regions.max(1) as f32;
    let wild_mean: f32 = (0..life::env::COUNT).filter(|&r| civ.pop[r] > 0.0).map(|r| civ.wild[r]).sum::<f32>() / regions.max(1) as f32;
    println!(
        "year {y:>5}: pop {:>12.0} in {regions:>4} regions | {cultures} cultures | villages {} towns {} cities {} great {} | {polities} polities, {wars} wars, {} trade | {} inventions | biggest {biggest} | game {game_mean:.3} wild {wild_mean:.3} | species {}",
        civ.total_pop(),
        kinds[Kind::Village as usize],
        kinds[Kind::Town as usize],
        kinds[Kind::City as usize],
        kinds[Kind::GreatCity as usize] + kinds[Kind::Metropolis as usize],
        civ.trade.len(),
        civ.inventions.len(),
        life.living().count()
    );
}
