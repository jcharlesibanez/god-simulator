//! 3D gradient (Perlin) noise and fractal sums.
//!
//! All terrain noise is sampled on the surface of the unit sphere, so the map
//! has no seam at the east-west wrap and no pinching artefacts at the poles.

// Rust: `crate::` paths start at this crate's root (lib.rs); each file is a module declared there with `pub mod`.
use crate::rng::Rng;

#[derive(Clone)]
pub struct Perlin {
    // Permutation table, doubled to 512 entries so lookups like perm[i + 1] never need wrapping.
    // Rust: fields without `pub` are private to this module. u8 = unsigned byte.
    perm: [u8; 512],
}

impl Perlin {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        // Start with 0..=255 and shuffle it with the seed: this is what makes each noise field unique.
        // Rust: `0..=255` includes 255. collect() turns an iterator into a collection; the annotation Vec<u8> tells it which kind.
        let mut p: Vec<u8> = (0..=255u8).collect();
        rng.shuffle(&mut p);
        // Copy the shuffled table twice in a row.
        let mut perm = [0u8; 512];
        for i in 0..512 {
            // Rust: `&` on integers is bitwise AND (here, i mod 256). On values, `&x` instead means "borrow x".
            perm[i] = p[i & 255];
        }
        // Rust: struct shorthand — `Perlin { perm }` means `Perlin { perm: perm }`.
        Perlin { perm }
    }

    // Quintic smoothstep 6t^5 - 15t^4 + 10t^3: smooth first and second derivatives, so no visible grid creases.
    #[inline]
    fn fade(t: f64) -> f64 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    // Dot product of the offset (x, y, z) with one of 12 edge-direction gradients picked by the hash.
    #[inline]
    fn grad(hash: u8, x: f64, y: f64, z: f64) -> f64 {
        // The low 4 bits pick the gradient.
        let h = hash & 15;
        // First component is x for half the gradients, y for the rest.
        // Rust: `if` is an expression and produces a value, so it can be assigned. Both branches must have the same type.
        let u = if h < 8 { x } else { y };
        // Second component is y, x, or z depending on the hash (Ken Perlin's reference mapping).
        let v = if h < 4 {
            y
        } else if h == 12 || h == 14 {
            x
        } else {
            z
        };
        // Bits 0 and 1 choose the signs of the two components.
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    }

    // Linear interpolation from a to b by t.
    #[inline]
    fn lerp(t: f64, a: f64, b: f64) -> f64 {
        a + t * (b - a)
    }

    /// Roughly in [-1, 1].
    pub fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        // Integer lattice cell containing the point.
        let xf = x.floor();
        let yf = y.floor();
        let zf = z.floor();
        // Wrap cell coordinates into the 256-entry permutation table.
        let xi = (xf as i64 & 255) as usize;
        let yi = (yf as i64 & 255) as usize;
        let zi = (zf as i64 & 255) as usize;
        // Position inside the cell, each in [0, 1).
        let x = x - xf;
        let y = y - yf;
        let z = z - zf;
        // Smoothed interpolation weights along each axis.
        let u = Self::fade(x);
        let v = Self::fade(y);
        let w = Self::fade(z);
        // Rust: a shared reference to avoid writing self.perm everywhere; no copy is made.
        let p = &self.perm;
        // Hash the eight cube corners by chaining permutation lookups (a/b = x side, second letter = y side).
        let a = p[xi] as usize + yi;
        let aa = p[a] as usize + zi;
        let ab = p[a + 1] as usize + zi;
        let b = p[xi + 1] as usize + yi;
        let ba = p[b] as usize + zi;
        let bb = p[b + 1] as usize + zi;

        // Trilinearly blend the eight corner contributions: first along x, then y, then z.
        Self::lerp(
            w,
            // The four corners on the near z face.
            Self::lerp(
                v,
                Self::lerp(u, Self::grad(p[aa], x, y, z), Self::grad(p[ba], x - 1.0, y, z)),
                Self::lerp(
                    u,
                    Self::grad(p[ab], x, y - 1.0, z),
                    Self::grad(p[bb], x - 1.0, y - 1.0, z),
                ),
            ),
            // The four corners on the far z face.
            Self::lerp(
                v,
                Self::lerp(
                    u,
                    Self::grad(p[aa + 1], x, y, z - 1.0),
                    Self::grad(p[ba + 1], x - 1.0, y, z - 1.0),
                ),
                Self::lerp(
                    u,
                    Self::grad(p[ab + 1], x, y - 1.0, z - 1.0),
                    Self::grad(p[bb + 1], x - 1.0, y - 1.0, z - 1.0),
                ),
            ),
        )
    }
}

/// Fractional Brownian motion: a sum of octaves of Perlin noise.
#[derive(Clone)]
pub struct Fbm {
    // One independently seeded Perlin field per octave.
    // Rust: a struct owns its fields; when an Fbm is dropped, its Vec of Perlins is freed automatically (no garbage collector, no manual free).
    octaves: Vec<Perlin>,
    // Frequency of the first (coarsest) octave.
    pub frequency: f64,
    // Frequency multiplier between octaves (slightly off 2 so octave lattices don't line up).
    pub lacunarity: f64,
    // Amplitude multiplier between octaves (0.5 = each finer octave counts half as much).
    pub gain: f64,
}

impl Fbm {
    pub fn new(seed: u64, octaves: usize, frequency: f64) -> Self {
        Fbm {
            // Seed each octave differently (7919 is prime) so they're uncorrelated.
            octaves: (0..octaves)
                // Rust: iterator chain — map transforms each item lazily; nothing runs until collect() pulls the values through.
                .map(|i| Perlin::new(seed.wrapping_add(i as u64 * 7919)))
                .collect(),
            frequency,
            lacunarity: 2.03,
            gain: 0.5,
        }
    }

    /// Roughly in [-1, 1].
    pub fn get(&self, p: [f64; 3]) -> f64 {
        // Running total, current amplitude, total amplitude (for normalising), current frequency.
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        let mut f = self.frequency;
        // Rust: .iter() yields references (&Perlin) to the items; .enumerate() pairs each with its index. The tuple is destructured right in the `for`.
        for (i, o) in self.octaves.iter().enumerate() {
            // Offset each octave so they don't share lattice points.
            let off = i as f64 * 17.31;
            // Add this octave's sample, scaled by its amplitude.
            sum += amp * o.get(p[0] * f + off, p[1] * f - off, p[2] * f + off * 0.5);
            norm += amp;
            // Next octave: quieter and finer.
            amp *= self.gain;
            f *= self.lacunarity;
        }
        // Normalise to the weighted average, then stretch by 1.6 because averaged noise rarely reaches ±1.
        sum / norm * 1.6
    }

    /// Ridged multifractal-ish: sharp crests, useful for mountain ranges. In [0, 1].
    pub fn ridged(&self, p: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        let mut f = self.frequency;
        for (i, o) in self.octaves.iter().enumerate() {
            // Different per-octave offset from get() so the two don't correlate.
            let off = i as f64 * 11.7;
            // 1 - |noise| peaks sharply where the noise crosses zero, which makes ridge lines.
            let n = 1.0 - o.get(p[0] * f + off, p[1] * f + off, p[2] * f - off).abs();
            // Squaring sharpens the crests and flattens the valleys.
            sum += amp * n * n;
            norm += amp;
            amp *= self.gain;
            f *= self.lacunarity;
        }
        // Weighted average stays in [0, 1].
        sum / norm
    }
}
