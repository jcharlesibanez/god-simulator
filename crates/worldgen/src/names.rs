//! Placeholder name generator. Players rename things; later phases will let
//! cultures name features in their own (LLM-generated) languages.

use crate::rng::Rng;

// Syllable parts: consonant onsets (empty strings let some syllables start with a vowel)...
const ONSETS: &[&str] = &[
    "b", "c", "d", "f", "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "z", "br", "dr",
    "kr", "th", "sh", "st", "gl", "tr", "vel", "mar", "or", "al", "", "",
];
// ...vowel nuclei (repeats make common vowels more likely)...
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "a", "e", "o", "ae", "ia", "ou", "y", "ea"];
// ...and optional ending consonants.
const CODAS: &[&str] = &["", "", "", "n", "r", "s", "l", "th", "nd", "rk", "m", "sh", "x"];

pub fn base_name(rng: &mut Rng) -> String {
    // Two or three syllables.
    let syllables = 2 + rng.below(2);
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
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Nameless".into(),
    }
}
