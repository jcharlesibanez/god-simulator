//! Invented languages. Each culture speaks one: a small sound inventory
//! (which consonants start syllables, which vowels, which consonants end
//! them) and a few habits (word length, favourite endings for places and
//! peoples). Names of settlements, polities and the culture itself come from
//! it, so a culture's names sound alike. When a culture splits, the daughter's
//! language is a mutation of the parent's: related, but drifting apart.
//!
//! The local language model is shown samples of each language, so the names
//! it invents fit the same sound.

use serde::{Deserialize, Serialize};
use worldgen::rng::Rng;

// The sounds every language picks from.
// Rust: `&[&str]` constants are slices of string literals baked into the program.
// Simple sounds make up most of every language; a few clusters and long vowels give each its flavour.
const ONSETS: &[&str] = &["p", "t", "k", "b", "d", "g", "m", "n", "s", "h", "r", "l", "v", "z", "f", "w", "y", "j", ""];
const CLUSTERS: &[&str] = &["sh", "th", "kh", "ts", "ch", "br", "tr", "kr", "st", "sk", "dr", "gl", "pl", "mb", "nd", "ny", "zh", "gw", "hl", "qu"];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u"];
const LONG: &[&str] = &["aa", "ei", "ou", "ae", "y", "ia", "ai", "ee", "oo", "au"];
const CODAS: &[&str] = &["n", "r", "s", "l", "m", "k", "t", "x", "z"];
const CODA_CLUSTERS: &[&str] = &["sh", "th", "nd", "rk", "ng", "st", "lt", "rn"];

/// One culture's way of making words.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Language {
    pub onsets: Vec<String>,
    pub vowels: Vec<String>,
    pub codas: Vec<String>,
    /// Chance that a syllable ends in a consonant.
    pub coda_rate: f32,
    /// Fewest and most syllables in a root word.
    pub min_syl: u8,
    pub max_syl: u8,
    /// Endings for place names and for the name of a people.
    pub place_endings: Vec<String>,
    pub folk_endings: Vec<String>,
    /// Seed for this language's own word stream.
    pub seed: u64,
}

// Pick `n` distinct items from `from` (fewer if there aren't that many).
// Rust: `Vec<String>` is returned so the language owns its sounds; `.to_string()` copies each &str.
fn choose(rng: &mut Rng, from: &[&str], n: usize) -> Vec<String> {
    // Rust: `to_vec()` copies the slice into a Vec we can shuffle.
    let mut pool = from.to_vec();
    rng.shuffle(&mut pool);
    pool.into_iter().take(n).map(|s| s.to_string()).collect()
}

impl Language {
    /// A new language from scratch.
    pub fn new(seed: u64) -> Language {
        let mut rng = Rng::derive(seed, 0x1A96);
        let n = 7 + rng.below(5);
        let mut onsets = choose(&mut rng, ONSETS, n);
        let n = rng.below(3);
        onsets.extend(choose(&mut rng, CLUSTERS, n));
        let n = 3 + rng.below(3);
        let mut vowels = choose(&mut rng, VOWELS, n);
        let n = rng.below(2);
        vowels.extend(choose(&mut rng, LONG, n));
        let n = 2 + rng.below(3);
        let mut codas = choose(&mut rng, CODAS, n);
        let n = rng.below(2);
        codas.extend(choose(&mut rng, CODA_CLUSTERS, n));
        let min_syl = 1;
        let max_syl = 2 + rng.below(2) as u8;
        let mut lang = Language {
            onsets,
            vowels,
            codas,
            coda_rate: rng.range(0.15, 0.55) as f32,
            min_syl,
            max_syl,
            place_endings: Vec::new(),
            folk_endings: Vec::new(),
            seed,
        };
        // Endings are themselves short words of the language.
        lang.place_endings = (0..3).map(|_| lang.syllable(&mut rng)).collect();
        lang.folk_endings = (0..2).map(|_| lang.ending(&mut rng)).collect();
        lang
    }

    /// A daughter language: most sounds kept, a few changed.
    pub fn mutate(&self, seed: u64) -> Language {
        let mut rng = Rng::derive(seed, 0x1A97);
        // Rust: `self.clone()` copies the whole Language so we can change the copy and leave the parent untouched.
        let mut l = self.clone();
        l.seed = seed;
        for _ in 0..1 + rng.below(3) {
            let k = rng.below(l.onsets.len());
            let pool = if rng.f64() < 0.2 { CLUSTERS } else { ONSETS };
            l.onsets[k] = pool[rng.below(pool.len())].to_string();
        }
        if rng.f64() < 0.6 {
            let k = rng.below(l.vowels.len());
            let pool = if rng.f64() < 0.2 { LONG } else { VOWELS };
            l.vowels[k] = pool[rng.below(pool.len())].to_string();
        }
        if rng.f64() < 0.5 {
            let k = rng.below(l.codas.len());
            l.codas[k] = CODAS[rng.below(CODAS.len())].to_string();
        }
        l.coda_rate = (l.coda_rate + rng.range(-0.15, 0.15) as f32).clamp(0.05, 0.8);
        if rng.f64() < 0.5 {
            let k = rng.below(l.place_endings.len());
            l.place_endings[k] = l.syllable(&mut rng);
        }
        if rng.f64() < 0.5 {
            let k = rng.below(l.folk_endings.len());
            l.folk_endings[k] = l.ending(&mut rng);
        }
        l
    }

    // One syllable: onset + vowel (+ coda).
    fn syllable(&self, rng: &mut Rng) -> String {
        // Rust: `format!` builds a new String; indexing a Vec<String> gives a String we borrow with `&`.
        let mut s = format!("{}{}", self.onsets[rng.below(self.onsets.len())], self.vowels[rng.below(self.vowels.len())]);
        if (rng.f64() as f32) < self.coda_rate {
            s.push_str(&self.codas[rng.below(self.codas.len())]);
        }
        s
    }

    // A short ending: a vowel, often followed by a consonant.
    fn ending(&self, rng: &mut Rng) -> String {
        let mut s = self.vowels[rng.below(self.vowels.len())].clone();
        if rng.f64() < 0.6 {
            s.push_str(&self.codas[rng.below(self.codas.len())]);
        }
        s
    }

    /// A root word, lower case (never an unfortunate English word).
    pub fn word(&self, rng: &mut Rng) -> String {
        for _ in 0..12 {
            let w = self.raw_word(rng);
            if !unfortunate(&w) {
                return w;
            }
        }
        "ana".to_string()
    }

    fn raw_word(&self, rng: &mut Rng) -> String {
        // Mostly two syllables; sometimes one, sometimes the language's longest.
        let n = match rng.below(6) {
            0 => self.min_syl as usize,
            5 => self.max_syl as usize,
            _ => 2,
        };
        let mut w = String::new();
        for _ in 0..n {
            w.push_str(&self.syllable(rng));
        }
        tidy(&w)
    }

    /// A place name, e.g. "Vashkeren".
    pub fn place(&self, rng: &mut Rng) -> String {
        loop {
            let p = self.raw_place(rng);
            if !unfortunate(&p) {
                return p;
            }
        }
    }

    fn raw_place(&self, rng: &mut Rng) -> String {
        let mut w = self.word(rng);
        // Some places just get a root word; many take one of the language's place endings.
        if rng.f64() < 0.5 && w.chars().count() <= 6 {
            w.push_str(&self.place_endings[rng.below(self.place_endings.len())]);
        }
        capitalise(&tidy(&w))
    }

    /// A name for a people, e.g. "Ashvari".
    pub fn folk(&self, rng: &mut Rng) -> String {
        loop {
            let mut w = self.word(rng);
            w.push_str(&self.folk_endings[rng.below(self.folk_endings.len())]);
            let w = capitalise(&tidy(&w));
            if !unfortunate(&w) {
                return w;
            }
        }
    }

    /// A few sample words, to show the language model how this language sounds.
    /// How alike two languages sound, 0 (nothing shared) to 1 (the same
    /// sounds): the overlap of their onsets, vowels and endings. Daughter
    /// languages share most; unrelated ones little.
    pub fn kinship(&self, other: &Language) -> f32 {
        // Rust: `iter().chain(..)` runs over all three lists as one.
        let all = |l: &Language| -> Vec<String> { l.onsets.iter().chain(&l.vowels).chain(&l.codas).cloned().collect() };
        let (a, b) = (all(self), all(other));
        let shared = a.iter().filter(|x| b.contains(x)).count();
        let union = a.len() + b.len() - shared;
        if union == 0 { 1.0 } else { shared as f32 / union as f32 }
    }

    pub fn sample(&self, n: usize) -> Vec<String> {
        let mut rng = Rng::derive(self.seed, 0x5A3);
        (0..n).map(|k| if k % 2 == 0 { self.word(&mut rng) } else { self.place(&mut rng) }).collect()
    }
}

// English words a generated name must not contain (or, for the short ones, be).
const NEVER_INSIDE: &[&str] = &[
    "fuck", "shit", "cunt", "penis", "vagin", "anus", "rape", "nazi", "slut", "whore", "fag", "nigg", "cock", "dick", "piss", "tits",
    "porn", "semen", "bitch", "kill", "hitler", "jizz", "dildo", "pube",
];
const NEVER_EQUAL: &[&str] = &["ass", "cum", "poo", "poop", "tit", "sex", "kkk", "fat", "die", "dead", "pee", "turd", "butt", "nob", "wank", "god", "hell"];

/// Whether a generated word would read as an unfortunate English word.
pub fn unfortunate(w: &str) -> bool {
    let l = w.to_lowercase();
    // Rust: `iter().any(|bad| ...)` stops at the first match.
    NEVER_INSIDE.iter().any(|bad| l.contains(bad)) || NEVER_EQUAL.iter().any(|bad| l == *bad)
}

/// Cleans up a raw word: no tripled letters, no more than two vowels or three
/// consonants in a row, and a sensible length.
pub fn tidy(w: &str) -> String {
    let is_vowel = |c: char| "aeiouy".contains(c);
    let mut out = String::new();
    // Rust: `chars()` walks the string's characters (Unicode scalar values), not bytes.
    for c in w.chars() {
        // Rust: `out.chars().rev().take(2)` looks at the last two characters written so far.
        let last: Vec<char> = out.chars().rev().take(3).collect();
        if last.len() >= 2 && last[0] == c && last[1] == c {
            continue;
        }
        let run = last.iter().take_while(|&&p| is_vowel(p) == is_vowel(c)).count();
        if (is_vowel(c) && run >= 2) || (!is_vowel(c) && run >= 3) {
            continue;
        }
        out.push(c);
    }
    // Rust: `chars().count()` counts characters; `take(12).collect()` keeps at most 12.
    if out.chars().count() > 10 {
        out = out.chars().take(10).collect();
    }
    if out.chars().count() < 2 {
        out.push('a');
    }
    out
}

/// "word" → "Word".
pub fn capitalise(w: &str) -> String {
    let mut c = w.chars();
    // Rust: `match` on the first character: Some(f) when the word isn't empty.
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
