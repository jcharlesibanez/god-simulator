// Rust: this file is the `tests` module declared at the bottom of lib.rs; `super::*` brings in the crate root's items.
use super::*;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use worldgen::{WorldParams, WorldSize};

// A small world with life and a people on its two biggest landmasses.
fn start(seed: u64) -> (World, Biosphere, Civ) {
    let world = worldgen::generate(&WorldParams { seed, size: WorldSize::Small, ..Default::default() });
    let mut life = Biosphere::generate(&world, &mut |_, _| {});
    // The most fertile region of each of the two biggest landmasses.
    let mut by_land: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for r in 0..COUNT {
        if life.env.capacity[r] > 0.0 && life.env.landmass[r] != worldgen::NO_FEATURE {
            by_land.entry(life.env.landmass[r]).or_default().push(r);
        }
    }
    let mut lands: Vec<Vec<usize>> = by_land.into_values().collect();
    lands.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let homes: Vec<usize> = lands
        .iter()
        .take(2)
        .filter_map(|v| v.iter().copied().max_by(|&x, &y| life.env.capacity[x].total_cmp(&life.env.capacity[y])))
        .collect();
    let traits = life::people::suggested_traits(&life.env, &homes);
    life.bring_forth("Folk", traits, life::People::default(), &homes).unwrap();
    let civ = Civ::begin(&world, &mut life).unwrap();
    (world, life, civ)
}

fn run(world: &World, life: &mut Biosphere, civ: &mut Civ, years: u64) {
    for _ in 0..years {
        life.tick();
        civ.tick(world, life);
    }
}

// One long history shared by several tests (computed once; each test clones what it needs).
// Rust: OnceLock runs the closure the first time `get_or_init` is called and hands everyone the same value after that.
fn history() -> &'static (World, Biosphere, Civ) {
    static H: OnceLock<(World, Biosphere, Civ)> = OnceLock::new();
    H.get_or_init(|| {
        let (world, mut life, mut civ) = start(7);
        run(&world, &mut life, &mut civ, 1500);
        (world, life, civ)
    })
}

#[test]
fn begins_as_separate_cultures_with_founding_knowledge() {
    let (_, life, civ) = start(7);
    // Two homelands on two landmasses: two cultures, each knowing a little already.
    assert_eq!(civ.cultures.len(), 2);
    for c in &civ.cultures {
        assert!(!c.know.inventions.is_empty(), "{} arrived knowing nothing", c.name);
        assert!(c.know.knows(Technique::Kindle), "{} can't make fire", c.name);
    }
    assert!(civ.total_pop() > 1000.0);
    // The life simulation now takes the people's numbers from civilisation.
    assert!(life.species[civ.people as usize].managed);
}

#[test]
fn deterministic() {
    let (w1, mut l1, mut c1) = start(3);
    let (w2, mut l2, mut c2) = start(3);
    run(&w1, &mut l1, &mut c1, 300);
    run(&w2, &mut l2, &mut c2, 300);
    assert_eq!(c1.total_pop().to_bits(), c2.total_pop().to_bits());
    assert_eq!(c1.inventions.len(), c2.inventions.len());
    // Rust: zip pairs up the two histories' inventions to compare them one by one.
    for (a, b) in c1.inventions.iter().zip(&c2.inventions) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.year, b.year);
    }
}

#[test]
fn history_unfolds() {
    let (_, life, civ) = history();
    assert!(civ.alive(life));
    let pop = civ.total_pop();
    assert!(pop.is_finite() && pop > 100_000.0, "population {pop}");
    assert!(civ.pop.iter().all(|p| p.is_finite() && *p >= 0.0));
    assert!(civ.settled(), "no one settled in 1500 years");
    assert!(civ.living_settlements().count() >= 5);
    assert!(civ.living_polities().count() >= 2, "too few polities");
    assert!(civ.inventions.len() >= 15, "only {} inventions", civ.inventions.len());
    // Every region with people has a culture, and every ruled region has a living ruler.
    for r in 0..COUNT {
        if civ.pop[r] > 0.0 {
            assert_ne!(civ.culture_of[r], NONE);
        }
        if civ.owner[r] != NONE {
            assert!(civ.polities[civ.owner[r] as usize].alive());
        }
    }
    // The chronicle has entries, and their texts render.
    assert!(civ.chronicle.len() >= 10);
    for e in &civ.chronicle {
        assert!(!civ.entry_text(e).is_empty());
    }
}

#[test]
fn inventions_use_materials_within_reach() {
    let (_, _, civ) = history();
    let mut rng = Rng::derive(1, 2);
    for (ci, c) in civ.cultures.iter().enumerate().filter(|(_, c)| c.vanished.is_none()) {
        for need in tech::Need::ALL {
            if let Some(cand) = civ.best_invention(ci, need, None, &mut rng) {
                for m in &cand.materials {
                    assert!(c.access.binary_search(m).is_ok(), "{} would use material {m} it can't reach", c.name);
                }
            }
        }
    }
    // An invention's effects come from its technique; it always helps something.
    for inv in &civ.inventions {
        assert!(!inv.effects.is_empty());
        assert!(!inv.materials.is_empty());
    }
}

#[test]
fn separate_peoples_invent_differently() {
    let (_, _, civ) = history();
    let (a, b) = (&civ.cultures[0], &civ.cultures[1]);
    // Each founding culture made inventions of its own, and they aren't the same list.
    let own = |c: &Culture| c.know.inventions.iter().filter(|&&i| civ.inventions[i as usize].culture == c.id).count();
    assert!(own(a) > 3 && own(b) > 3, "{} and {} invented {} and {}", a.name, b.name, own(a), own(b));
    assert_ne!(a.know.inventions, b.know.inventions);
}

#[test]
fn save_roundtrip() {
    let (world, life, civ) = history();
    let bytes = save::to_bytes(world, Some(life), Some(civ)).unwrap();
    let back = save::from_bytes(&bytes).unwrap();
    let (mut life2, mut civ2) = (back.life.unwrap(), back.civ.unwrap());
    life2.refresh_env(&back.world);
    civ2.prepare(&back.world, &life2);
    assert_eq!(civ2.cultures.len(), civ.cultures.len());
    assert_eq!(civ2.total_pop().to_bits(), civ.total_pop().to_bits());
    // Knowledge is rebuilt from the saved inventions.
    for (x, y) in civ.cultures.iter().zip(&civ2.cultures) {
        assert_eq!(x.know.caps, y.know.caps, "{} lost knowledge", x.name);
    }
    // And history goes on.
    run(&back.world, &mut life2, &mut civ2, 5);
    assert!(civ2.total_pop() > 0.0);
}

#[test]
fn territory_follows_ownership() {
    let (world, _, civ) = history();
    let costs = std::sync::Arc::new(territory::CostMap::new(world));
    let t = territory::compute(&costs, &civ.seeds(civ.land_cell()));
    let g = world.grid;
    // Every town of a polity stands on its own territory, and no water is claimed.
    for s in civ.living_settlements() {
        let o = civ.owner[s.region as usize];
        if o != NONE {
            assert_eq!(t.owner[s.cell as usize], o, "{} isn't on its polity's land", s.name);
        }
    }
    assert!((0..g.len()).all(|i| !world.is_water(i) || t.owner[i] == NONE));
    // Neighbouring polities get different colours.
    for i in 0..g.len() {
        let (x, y) = g.xy(i);
        let j = g.idx((x + 1) % g.width, y);
        let (a, b) = (t.owner[i], t.owner[j]);
        if a != NONE && b != NONE && a != b {
            assert_ne!(t.colors[a as usize], t.colors[b as usize]);
        }
    }
}

#[test]
fn names_are_decent() {
    let lang = language::Language::new(42);
    let mut rng = Rng::derive(5, 6);
    for _ in 0..2000 {
        for w in [lang.word(&mut rng), lang.place(&mut rng), lang.folk(&mut rng)] {
            assert!(!language::unfortunate(&w), "{w}");
            let n = w.chars().count();
            assert!((2..=16).contains(&n), "{w}");
        }
    }
}

#[test]
fn language_model_replies_apply_but_never_over_player_names() {
    let (world, life, mut civ) = start(7);
    let a = civ.next_ask().expect("something to ask");
    assert!(civ.prompt(a, &world, &life).is_some());
    // Rename a culture, then a reply for it arrives: the player's name stays.
    civ.rename(Named::Culture(0), "Riverfolk");
    civ.answer(asks::Ask::Culture(0), &[("name".into(), "Ashvari".into()), ("meaning".into(), "people of ash".into())]);
    assert_eq!(civ.cultures[0].name, "Riverfolk");
    civ.answer(asks::Ask::Culture(1), &[("name".into(), "Ommeri".into()), ("meaning".into(), "the tall ones".into())]);
    assert_eq!(civ.cultures[1].name, "Ommeri");
    assert!(civ.cultures[1].llm);
}

// For tuning the political map by eye: writes the polity raster as a PPM image
// (DUMP=path, DUMP_SEED=seed). Run with `cargo test -p civ dump_polity_raster -- --ignored`.
#[test]
#[ignore]
fn dump_polity_raster() {
    let seed: u64 = std::env::var("DUMP_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7);
    let (world, mut life, mut civ) = start(seed);
    run(&world, &mut life, &mut civ, 2500);
    let world = &world;
    let civ = &civ;
    let costs = std::sync::Arc::new(territory::CostMap::new(world));
    let t = territory::compute(&costs, &civ.seeds(civ.land_cell()));
    let s = worldgen::render::detail_scale(&world.grid);
    let r = worldgen::render::render(world, worldgen::render::MapMode::Political);
    // Half-size water mask, as the game makes it.
    let (w, h) = (r.width / 2, r.height / 2);
    let water: Vec<bool> = (0..w * h).map(|k| { let (x, y) = (k % w, k / w); r.water[2 * y * r.width + 2 * x] }).collect();
    let warp = worldgen::render::Warp::new(world);
    let px = render::polities(&world.grid, &t, &warp, &water, w, h, (s / 2).max(1));
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for k in 0..w * h {
        let a = px[k * 4 + 3] as f32 / 255.0;
        let base = if water[k] { [168u8, 200, 224] } else { [237, 225, 195] };
        for ch in 0..3 {
            out.push((base[ch] as f32 * (1.0 - a) + px[k * 4 + ch] as f32 * a) as u8);
        }
    }
    let path = std::env::var("DUMP").unwrap_or("/tmp/polities.ppm".into());
    std::fs::write(&path, out).unwrap();
    let nonzero = (0..w * h).filter(|&k| px[k * 4 + 3] > 0).count();
    println!("{w}x{h}, {nonzero} tinted pixels, owned cells {}", t.owner.iter().filter(|&&o| o != NONE).count());
}

#[test]
fn milestone_3_saves_load_and_begin_civilisation() {
    // A version 2 save (world + life with a people, no civilisation yet).
    let world = worldgen::generate(&WorldParams { seed: 7, size: WorldSize::Small, ..Default::default() });
    let mut life = Biosphere::generate(&world, &mut |_, _| {});
    let home = (0..COUNT).max_by(|&a, &b| life.env.capacity[a].total_cmp(&life.env.capacity[b])).unwrap();
    let traits = life::people::suggested_traits(&life.env, &[home]);
    life.bring_forth("Folk", traits, life::People::default(), &[home]).unwrap();
    let bytes = life::save::to_bytes(&world, Some(&life)).unwrap();
    let back = save::from_bytes(&bytes).unwrap();
    assert!(back.civ.is_none());
    let (w, mut l) = (back.world, back.life.unwrap());
    l.refresh_env(&w);
    let civ = Civ::begin(&w, &mut l).expect("the people's civilisation begins");
    assert_eq!(civ.cultures.len(), 1);
    assert!(civ.total_pop() > 0.0);
}

#[test]
fn progress_is_tracked_and_summarised() {
    let (_, _, civ) = history();
    use progress::{Track, TRACKS};
    // The world's best rung on every track matches its living cultures, and milestones only climb.
    assert_eq!(civ.progress.len(), TRACKS);
    for t in Track::ALL {
        let best = civ.living_cultures().map(|c| progress::level(c, t)).max().unwrap_or(0);
        assert!(civ.progress[t as usize] >= best, "{t:?}");
        let rungs: Vec<u8> = civ.milestones.iter().filter(|m| m.track == t).map(|m| m.level).collect();
        // Rust: `windows(2)` walks overlapping pairs, to check the list is strictly increasing.
        assert!(rungs.windows(2).all(|w| w[0] < w[1]), "{t:?} milestones {rungs:?}");
    }
    assert!(!civ.milestones.is_empty(), "no milestones in 1500 years");
    // A century report every hundred years.
    let reports = civ.chronicle.iter().filter(|e| matches!(e.kind, EntryKind::Progress { .. })).count();
    assert!(reports >= 10, "{reports} century reports");
    // Summaries read as text.
    let w = civ.world_summary();
    assert!(w.len() > 80 && !w.contains('?'), "{w}");
    for c in civ.living_cultures() {
        let s = civ.culture_summary(c.id);
        assert!(s.contains(&c.name) && s.ends_with('.'), "{s}");
        assert_eq!(civ.standings(c.id).len(), TRACKS);
    }
    if std::env::var("VERBOSE").is_ok() {
        println!("{w}\n");
        for c in civ.living_cultures().take(3) {
            println!("{}\n", civ.culture_summary(c.id));
        }
        for e in civ.chronicle.iter().filter(|e| matches!(e.kind, EntryKind::Progress { .. })) {
            println!("{}: {}", e.year - civ.begun, civ.entry_text(e));
        }
    }
}

#[test]
fn cultures_adapt_to_their_own_lands() {
    let (_, life, civ) = history();
    // The species stops drifting once civilisation runs it: its climate is still the one it began with.
    let (_, fresh, _) = start(7);
    let (now, then) = (&life.species[civ.people as usize].traits, &fresh.species[civ.people as usize].traits);
    assert_eq!(now.temp_opt.to_bits(), then.temp_opt.to_bits(), "the species' climate drifted under civilisation");
    // Each culture's climate follows its own people: it ends nearer their lands' mean temperature than where it began.
    let start_t = then.temp_opt;
    let mut moved = 0;
    for c in civ.living_cultures().filter(|c| c.pop > 1000.0) {
        let rs: Vec<usize> = (0..COUNT).filter(|&r| civ.culture_of[r] == c.id).collect();
        let w: f32 = rs.iter().map(|&r| civ.pop[r]).sum();
        let lived = rs.iter().map(|&r| civ.pop[r] * civ.land.temp[r]).sum::<f32>() / w;
        let k = c.climate.expect("every culture has a climate");
        assert!((k.temp_opt - lived).abs() <= (start_t - lived).abs() + 0.5, "{}: {:.1}° moved away from its lands' {:.1}°", c.name, k.temp_opt, lived);
        if (k.temp_opt - start_t).abs() > 0.5 {
            moved += 1;
        }
    }
    assert!(moved >= 1, "no culture adapted at all");
}

#[test]
fn century_report_reads_well() {
    let (_, _, civ) = history();
    for e in &civ.chronicle {
        let t = civ.entry_text(e);
        assert!(!t.contains("first the "), "{t}");
        assert!(!t.contains("one new invention, among them"), "{t}");
    }
}

// A bare invention of technique `t` giving `effects` (for testing how knowledge adds up).
fn bare_invention(id: u32, t: Technique, effects: Vec<(Cap, f32)>) -> Invention {
    Invention {
        id,
        technique: t,
        materials: vec![0],
        need: Need::Wonder,
        quality: 0.5,
        effects,
        culture: 0,
        year: 0,
        name: String::new(),
        description: String::new(),
        custom_name: false,
        llm: false,
    }
}

#[test]
fn rival_routes_fill_one_slot() {
    // Writing and knotted cords are rivals: knowing both gives the better one's records, not the sum.
    let inventions = vec![
        bare_invention(0, Technique::Mark, vec![(Cap::Records, 0.4)]),
        bare_invention(1, Technique::Knot, vec![(Cap::Records, 0.3)]),
        bare_invention(2, Technique::Print, vec![(Cap::Records, 0.5)]),
    ];
    let mats = materials::Materials::default();
    let mut k = tech::Know { inventions: vec![0, 1], ..Default::default() };
    k.recompute(&inventions, &mats, false);
    assert!((k.caps.get(Cap::Records) - 0.4).abs() < 1e-6, "records {}", k.caps.get(Cap::Records));
    // A technique outside the group still adds up.
    k.inventions.push(2);
    k.recompute(&inventions, &mats, false);
    assert!((k.caps.get(Cap::Records) - 0.9).abs() < 1e-6, "records {}", k.caps.get(Cap::Records));
    // So a worse rival is worth nothing to them, and a better one only its improvement.
    assert_eq!(k.gain(Technique::Knot, &[(Cap::Records, 0.35)], Need::Order), 0.0);
    assert!(k.gain(Technique::Knot, &[(Cap::Records, 0.6)], Need::Order) > 0.0);
    // Rivalry goes both ways round, and techniques in one group are all rivals.
    for t in Technique::ALL {
        for &r in t.rivals() {
            assert!(r.rivals().contains(&t), "{:?} names {:?} as a rival, but not the other way", t, r);
        }
        for u in Technique::ALL.iter().filter(|u| **u != t && u.group().is_some() && u.group() == t.group()) {
            assert!(t.rivals().contains(u), "{:?} and {:?} share a group but aren't rivals", t, u);
        }
    }
    assert!(Technique::ALL.len() == tech::TECHS && tech::TECHS <= 64, "known techniques are bits of a u64");
}

#[test]
fn traditional_peoples_hold_to_their_route() {
    let (_, _, civ) = history();
    let mut c = civ.cultures[0].clone();
    let inventions = vec![bare_invention(0, Technique::Mark, vec![(Cap::Records, 0.4)])];
    c.know = tech::Know { inventions: vec![0], ..Default::default() };
    c.know.recompute(&inventions, &materials::Materials::default(), false);
    // No rival known: no reluctance.
    assert_eq!(c.lock_in(Technique::Print), 1.0);
    c.curiosity = 0.95;
    let open = c.lock_in(Technique::Knot);
    c.curiosity = 0.05;
    let closed = c.lock_in(Technique::Knot);
    assert!(open > 0.4 && open < 0.8, "curious: {open}");
    assert!(closed < 0.12, "traditional: {closed}");
}

#[test]
fn ideas_are_rebuilt_from_local_materials() {
    let (_, _, civ) = history();
    let mut civ = civ.clone();
    let (a, b) = (0usize, 1usize);
    // A people that copies nothing exactly: everything it takes from the other it remakes.
    civ.cultures[a].curiosity = 0.0;
    let mut rng = Rng::derive(1, 2);
    let theirs: Vec<u32> = civ.cultures[b].know.inventions.iter().copied().filter(|i| !civ.cultures[a].know.inventions.contains(i)).collect();
    let before = civ.inventions.len();
    for &i in &theirs {
        civ.take_up(a, i, b as u32, &mut rng);
    }
    let rebuilt = civ.chronicle.iter().filter(|e| matches!(e.kind, EntryKind::Inspired { .. })).count();
    assert!(rebuilt > 0, "nothing of the {} was rebuilt by the {}", civ.cultures[b].name, civ.cultures[a].name);
    // A rebuilt idea is a new invention of the same technique, made from materials the learner can reach.
    for e in &civ.chronicle {
        if let EntryKind::Inspired { invention, source, .. } = e.kind {
            let (new, old) = (&civ.inventions[invention as usize], &civ.inventions[source as usize]);
            assert!(invention as usize >= before);
            assert_eq!(new.technique, old.technique);
            assert_ne!(new.materials, old.materials);
            assert_eq!(new.culture, a as u32);
            assert!(new.materials.iter().all(|m| civ.cultures[a].access.binary_search(m).is_ok()));
        }
    }
}

#[test]
fn small_cut_off_peoples_forget() {
    let (_, _, civ) = history();
    let mut civ = civ.clone();
    // The most knowing culture, reduced to a handful with no one to learn from.
    let ci = civ.living_cultures().max_by_key(|c| c.know.inventions.len()).unwrap().id as usize;
    let hardest = Technique::ALL.iter().filter(|&&t| civ.cultures[ci].know.knows(t)).map(|t| t.tier()).max().unwrap();
    assert!(hardest >= 2, "the test needs a culture with some hard crafts");
    civ.cultures[ci].pop = 60.0;
    civ.contact.clear();
    let mut rng = Rng::derive(3, 4);
    for _ in 0..60 {
        civ.forget(&mut rng);
        civ.cultures[ci].pop = 60.0;
    }
    let lost: Vec<Technique> = civ
        .chronicle
        .iter()
        .filter_map(|e| match e.kind {
            EntryKind::Forgot { culture, technique, .. } if culture as usize == ci => Some(technique),
            _ => None,
        })
        .collect();
    assert!(!lost.is_empty(), "nothing was forgotten");
    for t in &lost {
        assert!(!civ.cultures[ci].know.knows(*t), "{} still known", t.name());
    }
    // Founding crafts are never lost.
    for t in [Technique::Knap, Technique::Kindle, Technique::Carve] {
        assert!(!lost.contains(&t));
    }
}

#[test]
fn losing_a_craft_takes_what_rested_on_it() {
    let (_, _, civ) = history();
    // For every craft of every culture: after losing it, nothing they still know was opened by it alone.
    for c in civ.living_cultures() {
        let ci = c.id as usize;
        for t in Technique::ALL.iter().copied().filter(|&t| c.know.knows(t) && t.tier() > 0) {
            let mut x = civ.clone();
            let open_before: Vec<bool> = {
                let ctx = x.ctx(ci);
                Technique::ALL.iter().map(|u| u.unlocked(&ctx)).collect()
            };
            x.lose(ci, t, spread::Loss::Collapse);
            let k = &x.cultures[ci].know;
            assert!(!k.knows(t));
            let ctx = x.ctx(ci);
            for (j, u) in Technique::ALL.iter().enumerate() {
                if k.knows(*u) && open_before[j] {
                    assert!(u.unlocked(&ctx), "{}: losing {} left {} standing on nothing", c.name, t.name(), u.name());
                }
            }
        }
    }
}

#[test]
fn old_saves_gain_the_balloon_rung() {
    let (world, life, civ) = history();
    let mut civ = civ.clone();
    // As a save from before rival routes: "By air" had two rungs, and someone had flown.
    civ.routes = false;
    let air = progress::Track::Air as usize;
    civ.progress[air] = 1;
    civ.milestones.push(progress::Milestone { year: civ.year, track: progress::Track::Air, level: 1, culture: 0 });
    civ.prepare(world, life);
    assert_eq!(civ.progress[air], 2);
    assert_eq!(civ.milestones.last().unwrap().level, 2);
    assert!(civ.routes);
}
