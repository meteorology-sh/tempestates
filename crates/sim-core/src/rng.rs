//! SplitMix64 generator. Small, fast, and bit-identical on every target.

/// A seeded pseudo-random generator.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
    spare: Option<f64>,
}

const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

fn finalize(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn to_unit(z: u64) -> f64 {
    (z >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

/// Random access into the stream of `Rng::new(seed)`. SplitMix64 is a counter
/// generator, so draw `m` can be computed directly; the step uses this to give every
/// particle its own draws without a shared cursor, so particles can be stepped in any
/// order or in parallel and reproduce the sequential stream exactly.
#[derive(Clone, Copy, Debug)]
pub struct Stream {
    seed: u64,
    /// Uniform draws consumed before the first normal.
    offset: u64,
}

impl Stream {
    /// The stream of `Rng::new(seed)` after `offset` calls to `uniform` (and none to
    /// `normal`, so no spare is pending).
    pub fn new(seed: u64, offset: u64) -> Self {
        Self { seed, offset }
    }

    /// The `m`-th uniform of the stream (0-based, before the offset).
    pub fn uniform_at(seed: u64, m: u64) -> f64 {
        to_unit(finalize(
            seed.wrapping_add(GAMMA.wrapping_mul(m.wrapping_add(1))),
        ))
    }

    /// The Box–Muller pair `p` (normals `2p` and `2p + 1`) after the offset.
    fn pair(&self, p: u64) -> (f64, f64) {
        let m = self.offset + 2 * p;
        let u1 = 1.0 - Self::uniform_at(self.seed, m);
        let u2 = Self::uniform_at(self.seed, m + 1);
        let r = libm::sqrt(-2.0 * libm::log(u1));
        let theta = core::f64::consts::TAU * u2;
        (r * libm::cos(theta), r * libm::sin(theta))
    }

    /// Normals `j`, `j + 1`, `j + 2` of the stream, equal to the values `Rng::normal`
    /// returns on its `j`-th to `j + 2`-th calls.
    pub fn three_normals(&self, j: u64) -> [f64; 3] {
        let p = j / 2;
        let (a, b) = self.pair(p);
        let (c, d) = self.pair(p + 1);
        if j % 2 == 0 {
            [a, b, c]
        } else {
            [b, c, d]
        }
    }
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed,
            spare: None,
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1) with 53 bits of precision.
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Standard normal by Box–Muller, using `libm` so results match across targets.
    pub fn normal(&mut self) -> f64 {
        if let Some(z) = self.spare.take() {
            return z;
        }
        let u1 = 1.0 - self.uniform(); // (0, 1]
        let u2 = self.uniform();
        let r = libm::sqrt(-2.0 * libm::log(u1));
        let theta = core::f64::consts::TAU * u2;
        self.spare = Some(r * libm::sin(theta));
        r * libm::cos(theta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_reference_vector() {
        // Published first output for seed 0.
        assert_eq!(Rng::new(0).next_u64(), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn uniform_is_in_unit_interval() {
        let mut r = Rng::new(7);
        for _ in 0..10_000 {
            let u = r.uniform();
            assert!((0.0..1.0).contains(&u));
        }
    }

    #[test]
    fn stream_reproduces_the_sequential_generator() {
        let (seed, offset) = (20260101_u64, 37_u64);
        let mut r = Rng::new(seed);
        for m in 0..offset {
            assert_eq!(r.uniform(), Stream::uniform_at(seed, m));
        }
        let seq: Vec<f64> = (0..60).map(|_| r.normal()).collect();
        let s = Stream::new(seed, offset);
        for j in 0..58 {
            let three = s.three_normals(j as u64);
            assert_eq!(three, [seq[j], seq[j + 1], seq[j + 2]], "j {j}");
        }
    }

    #[test]
    fn normal_has_unit_moments() {
        let mut r = Rng::new(42);
        let n = 200_000;
        let (mut s, mut s2) = (0.0, 0.0);
        for _ in 0..n {
            let z = r.normal();
            s += z;
            s2 += z * z;
        }
        let mean = s / n as f64;
        let var = s2 / n as f64 - mean * mean;
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!((var - 1.0).abs() < 0.02, "var {var}");
    }
}
