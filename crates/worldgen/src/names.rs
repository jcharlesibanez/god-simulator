//! Placeholder name generator. Players rename things; later phases will let
//! cultures name features in their own (LLM-generated) languages.

use crate::rng::Rng;

const ONSETS: &[&str] = &[
    "b", "c", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "z", "br", "dr",
    "kr", "th", "sh", "st", "gl", "tr", "vel", "mar", "or", "al", "", "",
];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "a", "e", "o", "ae", "ia", "ou", "y", "ea"];
const CODAS: &[&str] = &["", "", "", "n", "r", "s", "l", "th", "nd", "rk", "m", "sh", "x"];

pub fn base_name(rng: &mut Rng) -> String {
    let syllables = 2 + rng.below(2);
    let mut s = String::new();
    for k in 0..syllables {
        s.push_str(ONSETS[rng.below(ONSETS.len())]);
        s.push_str(VOWELS[rng.below(VOWELS.len())]);
        if k + 1 == syllables || rng.below(3) == 0 {
            s.push_str(CODAS[rng.below(CODAS.len())]);
        }
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Nameless".into(),
    }
}
