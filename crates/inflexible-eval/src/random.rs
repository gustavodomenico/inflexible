//! The pseudo-random generator behind the `Random` capability (decision 0030).
//!
//! [`Generator`] is xoshiro256** (Blackman and Vigna, 2018), seeded from one `u64` through
//! SplitMix64, as its authors recommend. Both are a few lines, well known and well tested, so
//! the interpreter needs no dependency for them. It is not meant for cryptography.
//!
//! The host owns the generator: the CLI seeds it from the operating system ([`os_seed`]), tests
//! and the examples use [`FIXED_SEED`] so their results never change, and the playground uses a
//! seed that the browser passes with each run.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use num_bigint::{BigInt, BigUint};

/// The seed of the generator of `inflexible test` and of [`BufferedHost`](crate::BufferedHost):
/// with it, a program that takes a `Random` gives the same results on every run.
pub const FIXED_SEED: u64 = 0;

/// xoshiro256**: 256 bits of state, a period of 2^256 - 1, and 64 bits per step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generator {
    state: [u64; 4],
}

impl Generator {
    /// A generator whose state is filled by SplitMix64 from `seed`. SplitMix64 never gives four
    /// zeros in a row, so every seed, 0 included, gives a valid state.
    pub fn from_seed(seed: u64) -> Self {
        let mut mix = SplitMix64 { state: seed };
        Self {
            state: [mix.next(), mix.next(), mix.next(), mix.next()],
        }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = *s1 << 17;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= t;
        *s3 = s3.rotate_left(45);
        result
    }

    /// A float in [0, 1): the top 53 bits of the next step, so every result is a multiple of
    /// 2^-53 and each is equally likely.
    pub fn float(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / (1u64 << 53) as f64;
        (self.next_u64() >> 11) as f64 * SCALE
    }

    /// An integer in [`start`, `end`), each equally likely, or `None` when the range is empty
    /// (`end <= start`). `Int` has arbitrary precision, so the range may be wider than 64 bits:
    /// a number of as many random bits as `end - start - 1` has is drawn, and drawn again while
    /// it is outside the range (fewer than two draws on average).
    pub fn int(&mut self, start: &BigInt, end: &BigInt) -> Option<BigInt> {
        if end <= start {
            return None;
        }
        let width = (end - start)
            .to_biguint()
            .expect("the range is not empty, so its width is positive");
        let bits = (&width - 1u32).bits();
        let words = bits.div_ceil(64) as usize;
        loop {
            let mut digits: Vec<u64> = (0..words).map(|_| self.next_u64()).collect();
            if let Some(top) = digits.last_mut() {
                let used = bits % 64;
                if used != 0 {
                    *top &= (1u64 << used) - 1;
                }
            }
            let candidate = BigUint::from_slice(&as_u32_digits(&digits));
            if candidate < width {
                return Some(start + BigInt::from(candidate));
            }
        }
    }
}

/// `words`, least significant first, as 32-bit digits, least significant first.
fn as_u32_digits(words: &[u64]) -> Vec<u32> {
    words
        .iter()
        .flat_map(|word| [*word as u32, (*word >> 32) as u32])
        .collect()
}

/// SplitMix64 (Steele, Lea and Flood, 2014), used only to fill the state of [`Generator`].
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// A seed that differs on every run: the keys the standard library draws from the operating
/// system for `HashMap` (`RandomState`), mixed with the time and the process id, so two
/// programs started in the same instant still differ.
pub fn os_seed() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    hasher.write_u128(nanos);
    hasher.write_u32(std::process::id());
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first outputs of the reference implementation of SplitMix64 from seed 0.
    #[test]
    fn splitmix64_matches_the_reference() {
        let mut mix = SplitMix64 { state: 0 };
        assert_eq!(mix.next(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(mix.next(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(mix.next(), 0x06C4_5D18_8009_454F);
    }

    /// The first outputs of the reference implementation of xoshiro256** from the state
    /// `[1, 2, 3, 4]`.
    #[test]
    fn xoshiro256_star_star_matches_the_reference() {
        let mut generator = Generator {
            state: [1, 2, 3, 4],
        };
        assert_eq!(generator.next_u64(), 11_520);
        assert_eq!(generator.next_u64(), 0);
        assert_eq!(generator.next_u64(), 1_509_978_240);
        assert_eq!(generator.next_u64(), 1_215_971_899_390_074_240);
    }

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let mut a = Generator::from_seed(FIXED_SEED);
        let mut b = Generator::from_seed(FIXED_SEED);
        let first: Vec<u64> = (0..5).map(|_| a.next_u64()).collect();
        let second: Vec<u64> = (0..5).map(|_| b.next_u64()).collect();
        assert_eq!(first, second);
        let mut other = Generator::from_seed(1);
        assert_ne!(first[0], other.next_u64());
    }

    #[test]
    fn floats_stay_in_the_unit_interval() {
        let mut generator = Generator::from_seed(7);
        for _ in 0..10_000 {
            let x = generator.float();
            assert!((0.0..1.0).contains(&x), "{x}");
        }
    }

    #[test]
    fn ints_cover_the_range_and_nothing_else() {
        let mut generator = Generator::from_seed(FIXED_SEED);
        let (start, end) = (BigInt::from(1), BigInt::from(7));
        let mut seen = [0u32; 6];
        for _ in 0..6_000 {
            let n = generator.int(&start, &end).expect("not empty");
            let index = usize::try_from(n - 1u32).expect("in range");
            seen[index] += 1;
        }
        assert!(seen.iter().all(|&count| count > 800), "{seen:?}");
    }

    #[test]
    fn ints_work_past_64_bits_and_for_a_single_value() {
        let mut generator = Generator::from_seed(3);
        let start = BigInt::from(-5);
        let end = BigInt::from(u128::MAX);
        for _ in 0..100 {
            let n = generator.int(&start, &end).expect("not empty");
            assert!(n >= start && n < end);
        }
        let one = generator.int(&BigInt::from(9), &BigInt::from(10));
        assert_eq!(one, Some(BigInt::from(9)));
    }

    #[test]
    fn an_empty_range_has_no_int() {
        let mut generator = Generator::from_seed(FIXED_SEED);
        assert_eq!(generator.int(&BigInt::from(3), &BigInt::from(3)), None);
        assert_eq!(generator.int(&BigInt::from(3), &BigInt::from(-3)), None);
    }

    #[test]
    fn os_seeds_differ() {
        assert_ne!(os_seed(), os_seed());
    }
}
