//! A tiny deterministic RNG (SplitMix64).
//!
//! We use our own instead of `rand` so that world generation stays bit-for-bit
//! reproducible across dependency upgrades: the same seed must always give the
//! same world, forever, or old saves/seeds stop meaning anything.

// The whole RNG state is one 64-bit counter.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // XOR with a constant so seed 0 doesn't start from an all-zero state.
        Rng(seed ^ 0x5DEE_CE66_D1CE_4E5B)
    }

    /// An independent stream derived from this one's seed and a salt, so that
    /// adding a new generation step never perturbs the others.
    pub fn derive(seed: u64, salt: u64) -> Self {
        // Multiply by the golden-ratio constant to spread nearby seeds apart, then mix in the salt.
        let mut r = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt);
        // Discard one output so the first value is already well mixed.
        r.next_u64();
        r
    }

    pub fn next_u64(&mut self) -> u64 {
        // SplitMix64: advance the counter by the golden-ratio increment...
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        // ...then scramble it with two xor-shift-multiply rounds and a final xor-shift.
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn f64(&mut self) -> f64 {
        // Keep the top 53 bits (an f64 mantissa's worth) and divide by 2^53.
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        // Scale the unit sample into [lo, hi).
        lo + (hi - lo) * self.f64()
    }

    /// Uniform integer in [0, n).
    pub fn below(&mut self, n: usize) -> usize {
        // Modulo is slightly biased for huge n, which doesn't matter here; max(1) avoids dividing by zero.
        (self.next_u64() % n.max(1) as u64) as usize
    }

    /// Uniformly distributed point on the unit sphere.
    pub fn unit_vec3(&mut self) -> [f64; 3] {
        // Rejection sampling: pick points in the cube until one lands inside the unit ball.
        loop {
            let v = [
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
            ];
            // Squared length of the candidate.
            let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            // Reject points outside the ball (which would skew toward the cube's corners) and near-zero vectors.
            if l2 > 1e-6 && l2 <= 1.0 {
                // Normalise onto the sphere's surface.
                let l = l2.sqrt();
                return [v[0] / l, v[1] / l, v[2] / l];
            }
        }
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        // Fisher-Yates: walk backward, swapping each slot with a random earlier (or same) slot.
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}
