//! Placeholder name generator. Players rename things; later phases will let
//! cultures name features in their own (LLM-generated) languages.

use crate::rng::Rng;

// Syllable parts: consonant onsets (empty strings let some syllables start with a vowel)...
// Rust: &[&str] is a slice of string slices; the data is baked into the program, so it needs no allocation.
const ONSETS: &[&str] = &[
    "b", "c", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "z", "br", "dr",
    "kr", "th", "sh", "st", "gl", "tr", "vel", "mar", "or", "al", "", "",
];
// ...vowel nuclei (repeats make common vowels more likely)...
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "a", "e", "o", "ae", "ia", "ou", "y", "ea"];
// ...and optional ending consonants.
const CODAS: &[&str] = &["", "", "", "n", "r", "s", "l", "th", "nd", "rk", "m", "sh", "x"];

// Rust: returns an owned String the caller now owns.
pub fn base_name(rng: &mut Rng) -> String {
    // Two or three syllables.
    let syllables = 2 + rng.below(2);
    // Rust: String::new() is empty; push_str appends a &str.
    let mut s = String::new();
    for k in 0..syllables {
        // Each syllable is onset + vowel...
        s.push_str(ONSETS[rng.below(ONSETS.len())]);
        s.push_str(VOWELS[rng.below(VOWELS.len())]);
        // ...plus a coda on the last syllable, and on a third of the others.
        if k + 1 == syllables || rng.below(3) == 0 {
            s.push_str(CODAS[rng.below(CODAS.len())]);
        }
    }
    // Capitalise the first letter.
    // Rust: Rust strings are UTF-8, so you iterate characters with .chars() rather than indexing bytes.
    let mut c = s.chars();
    // Rust: next() returns Option<char>. Upper-casing can yield several chars, so it's collected into a String, then the rest is appended with `+`.
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Nameless".into(),
    }
}
