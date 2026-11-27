//! 3D gradient (Perlin) noise and fractal sums.
//!
//! All terrain noise is sampled on the surface of the unit sphere, so the map
//! has no seam at the east-west wrap and no pinching artefacts at the poles.

use crate::rng::Rng;

#[derive(Clone)]
pub struct Perlin {
    perm: [u8; 512],
}

impl Perlin {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut p: Vec<u8> = (0..=255u8).collect();
        rng.shuffle(&mut p);
        let mut perm = [0u8; 512];
        for i in 0..512 {
            perm[i] = p[i & 255];
        }
        Perlin { perm }
    }

    #[inline]
    fn fade(t: f64) -> f64 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    #[inline]
    fn grad(hash: u8, x: f64, y: f64, z: f64) -> f64 {
        let h = hash & 15;
        let u = if h < 8 { x } else { y };
        let v = if h < 4 {
            y
        } else if h == 12 || h == 14 {
            x
        } else {
            z
        };
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    }

    #[inline]
    fn lerp(t: f64, a: f64, b: f64) -> f64 {
        a + t * (b - a)
    }

    /// Roughly in [-1, 1].
    pub fn get(&self, x: f64, y: f64, z: f64) -> f64 {
        let xf = x.floor();
        let yf = y.floor();
        let zf = z.floor();
        let xi = (xf as i64 & 255) as usize;
        let yi = (yf as i64 & 255) as usize;
        let zi = (zf as i64 & 255) as usize;
        let x = x - xf;
        let y = y - yf;
        let z = z - zf;
        let u = Self::fade(x);
        let v = Self::fade(y);
        let w = Self::fade(z);
        let p = &self.perm;
        let a = p[xi] as usize + yi;
        let aa = p[a] as usize + zi;
        let ab = p[a + 1] as usize + zi;
        let b = p[xi + 1] as usize + yi;
        let ba = p[b] as usize + zi;
        let bb = p[b + 1] as usize + zi;

        Self::lerp(
            w,
            Self::lerp(
                v,
                Self::lerp(u, Self::grad(p[aa], x, y, z), Self::grad(p[ba], x - 1.0, y, z)),
                Self::lerp(
                    u,
                    Self::grad(p[ab], x, y - 1.0, z),
                    Self::grad(p[bb], x - 1.0, y - 1.0, z),
                ),
            ),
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
    octaves: Vec<Perlin>,
    pub frequency: f64,
    pub lacunarity: f64,
    pub gain: f64,
}

impl Fbm {
    pub fn new(seed: u64, octaves: usize, frequency: f64) -> Self {
        Fbm {
            octaves: (0..octaves)
                .map(|i| Perlin::new(seed.wrapping_add(i as u64 * 7919)))
                .collect(),
            frequency,
            lacunarity: 2.03,
            gain: 0.5,
        }
    }

    /// Roughly in [-1, 1].
    pub fn get(&self, p: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        let mut f = self.frequency;
        for (i, o) in self.octaves.iter().enumerate() {
            // Offset each octave so they don't share lattice points.
            let off = i as f64 * 17.31;
            sum += amp * o.get(p[0] * f + off, p[1] * f - off, p[2] * f + off * 0.5);
            norm += amp;
            amp *= self.gain;
            f *= self.lacunarity;
        }
        sum / norm * 1.6
    }

    /// Ridged multifractal-ish: sharp crests, useful for mountain ranges. In [0, 1].
    pub fn ridged(&self, p: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        let mut amp = 1.0;
        let mut norm = 0.0;
        let mut f = self.frequency;
        for (i, o) in self.octaves.iter().enumerate() {
            let off = i as f64 * 11.7;
            let n = 1.0 - o.get(p[0] * f + off, p[1] * f + off, p[2] * f - off).abs();
            sum += amp * n * n;
            norm += amp;
            amp *= self.gain;
            f *= self.lacunarity;
        }
        sum / norm
    }
}
