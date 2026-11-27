//! Names for species: a descriptive common name ("Woolly grazer") from the
//! species' traits, and an invented scientific name ("Velmarus korai").
//! Placeholder until Milestone 4's local LLM; the player can rename anything.

use crate::species::{Diet, Traits};
use std::collections::HashSet;
use worldgen::names::base_name;
use worldgen::rng::Rng;

// Pick one item from a list at random.
// Rust: a generic function over any element type T. `&'a [T]` borrows a slice and the returned `&'a T` borrows from the same slice; the shared lifetime 'a tells the compiler the result can't outlive the list.
fn pick<'a, T>(rng: &mut Rng, items: &'a [T]) -> &'a T {
    &items[rng.below(items.len())]
}

/// A genus name, e.g. "Velmarus". Latin-ish endings hint at the body plan.
pub fn genus(rng: &mut Rng, t: &Traits) -> String {
    let stem = base_name(rng);
    // Rust: `let x = if ... { a } else { b };` picks a slice of endings; the arms must have the same type (&[&str]).
    let endings: &[&str] = if t.flight {
        &["ornis", "ptera", "avis", "ix"]
    } else if t.mass_kg > 500.0 {
        &["therium", "odon", "saurus", "us"]
    } else if t.diet() == Diet::Carnivore {
        &["felis", "odon", "ops", "us"]
    } else {
        &["us", "a", "on", "is", "ops"]
    };
    // Drop a trailing vowel so "Vela" + "us" reads "Velus".
    // Rust: trim_end_matches takes a closure deciding which trailing characters to strip; it returns a &str borrowing from `stem`.
    let stem = stem.trim_end_matches(|c: char| "aeiouy".contains(c));
    format!("{stem}{}", pick(rng, endings))
}

/// A species epithet, e.g. "korai" (always lower-case).
pub fn epithet(rng: &mut Rng) -> String {
    let stem = base_name(rng).to_lowercase();
    let stem = stem.trim_end_matches(|c: char| "aeiouy".contains(c));
    format!("{stem}{}", pick(rng, &["i", "ae", "is", "ensis", "us", "a"]))
}

/// A common name that isn't already in `used` (the name is added to `used`).
// Rust: `&mut HashSet<String>` borrows the set mutably, so this function can record the new name in the caller's set.
pub fn common_name(rng: &mut Rng, t: &Traits, used: &mut HashSet<String>) -> String {
    // Try a few combinations; fall back to adding a number.
    for attempt in 0..40 {
        let noun = noun(rng, t);
        let adj = adjective(rng, t);
        // Some names are just the noun with an adjective; later attempts stack two adjectives.
        let name = if attempt < 20 {
            format!("{adj} {noun}")
        } else {
            format!("{} {}", adj, format!("{} {noun}", adjective(rng, t)).to_lowercase())
        };
        // Sentence case: "Woolly grazer".
        let name = sentence_case(&name);
        // Rust: insert returns true only if the value was not already present.
        if used.insert(name.clone()) {
            return name;
        }
    }
    let mut k = 2;
    let base = sentence_case(&format!("{} {}", adjective(rng, t), noun(rng, t)));
    // Rust: `loop` runs until `return`; `contains` takes a reference to the value being searched for.
    loop {
        let name = format!("{base} {k}");
        if !used.contains(&name) {
            used.insert(name.clone());
            return name;
        }
        k += 1;
    }
}

fn sentence_case(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut c = lower.chars();
    // Rust: next() takes the first character (an Option<char>); the rest of the iterator is turned back into a &str with as_str().
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// What kind of animal it is, from body plan, diet and size.
fn noun(rng: &mut Rng, t: &Traits) -> &'static str {
    let m = t.mass_kg;
    // Rust: a match on a tuple of (bool, Diet) lets us branch on two things at once; `_` ignores a position.
    let opts: &[&str] = match (t.flight, t.diet()) {
        (true, Diet::Carnivore) if m > 2.0 => &["eagle", "talonwing", "skyhunter"],
        (true, Diet::Carnivore) => &["hawk", "shrike", "swiftling"],
        (true, Diet::Omnivore) => &["crow", "chatterwing", "jay"],
        (true, Diet::Herbivore) if m < 0.2 => &["finch", "seedwing", "warbler"],
        (true, Diet::Herbivore) => &["pigeon", "fruitwing", "glider"],
        (false, Diet::Herbivore) if m > 2000.0 => &["behemoth", "titan", "mammoth"],
        (false, Diet::Herbivore) if m > 150.0 => {
            if t.forest > 0.5 { &["browser", "elk", "tapir"] } else { &["grazer", "bison", "ox"] }
        }
        (false, Diet::Herbivore) if m > 15.0 => {
            if t.forest > 0.5 { &["deer", "duiker", "treebuck"] } else { &["antelope", "strider", "gazelle"] }
        }
        (false, Diet::Herbivore) if m > 1.0 => &["hare", "hopper", "rooter", "hyrax"],
        (false, Diet::Herbivore) => &["vole", "gnawer", "burrower", "mouse"],
        (false, Diet::Omnivore) if m > 80.0 => &["bear", "bruin", "forager"],
        (false, Diet::Omnivore) if m > 5.0 => &["boar", "badger", "raccoon"],
        (false, Diet::Omnivore) => &["shrew", "scuttler", "opossum"],
        (false, Diet::Carnivore) if m > 80.0 => &["stalker", "dreadcat", "prowler"],
        (false, Diet::Carnivore) if m > 8.0 => &["wolf", "hunter", "lurker"],
        (false, Diet::Carnivore) => &["weasel", "snapper", "marten"],
    };
    // Rust: `*pick(..)` copies the &'static str out of the slice element (&&str → &str).
    *pick(rng, opts)
}

// A describing word from climate, habitat, size or colour.
fn adjective(rng: &mut Rng, t: &Traits) -> &'static str {
    // Collect fitting adjectives, then choose one.
    // Rust: a Vec<&'static str> we push into conditionally; extend_from_slice appends a whole slice.
    let mut opts: Vec<&'static str> = Vec::new();
    if t.temp_opt < -2.0 {
        opts.extend_from_slice(&["woolly", "frost", "snow", "tundra"]);
    } else if t.temp_opt > 24.0 {
        opts.extend_from_slice(&["sun", "ember", "jungle"]);
    }
    if t.moist_opt < 0.2 {
        opts.extend_from_slice(&["dune", "sand", "dust"]);
    } else if t.moist_opt > 0.75 {
        opts.extend_from_slice(&["marsh", "mist", "fen"]);
    }
    if t.forest > 0.7 {
        opts.extend_from_slice(&["forest", "shade", "thicket"]);
    } else if t.forest < 0.2 {
        opts.extend_from_slice(&["plains", "steppe", "meadow"]);
    }
    if t.mass_kg > 1000.0 {
        opts.push("great");
    }
    if t.sociality > 0.75 {
        opts.push("herding");
    }
    if t.temperament > 0.8 {
        opts.extend_from_slice(&["fierce", "savage"]);
    }
    // Colour words from the coat.
    let [r, g, b] = t.color;
    // Rust: destructuring an array pattern `[r, g, b]` unpacks its three elements.
    let (r, g, b) = (r as i32, g as i32, b as i32);
    if r > 200 && g > 200 && b > 200 {
        opts.push("white");
    } else if r + g + b < 160 {
        opts.push("black");
    } else if r > g + 40 && r > b + 40 {
        opts.extend_from_slice(&["red", "russet"]);
    } else if (r - g).abs() < 20 && (g - b).abs() < 20 {
        opts.push("grey");
    } else if r > b + 30 && g > b + 10 {
        opts.extend_from_slice(&["tawny", "golden"]);
    }
    opts.extend_from_slice(&["striped", "spotted", "lesser", "common", "crested", "long-tailed"]);
    *pick(rng, &opts)
}
