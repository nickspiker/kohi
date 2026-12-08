//! How much a physical source's next reading cannot be guessed, measured as the readings come.
//!
//! A reading is a number (a counter's value, a sensor's raw word).
//! Its symbol is the low byte of its difference from the reading before, so a slow drift (a temperature, a clock that only counts) falls away and what is left is the noise in the low bits.
//! Readings are judged a window at a time, 2^`WINDOW_LOG2` of them, by the two guesses an observer would make first:
//! - the most common symbol of the window (a line that barely moves is mostly one symbol);
//! - the symbol seen some fixed number of readings ago, for every distance up to `LAGS` (mains hum in a microphone, a sensor's own filter, any short period).
//! The better guess's hits, raised by three standard deviations so a lucky window is not over-credited, give the chance p of guessing a reading, and the window is worth -log2(p) bits a reading.
//! A quarter of that is credited (`DERATE_LOG2`), for two reasons, a half each.
//! - The symbol is a difference, and a difference of two readings can look up to twice as hard to guess as a reading is: for readings drawn alike and apart, the chance two are equal is at least the square of the commonest reading's chance, so the difference's measure is at most twice the reading's, and half of it is never over.
//! - The two guesses are the cheap ones, not every one an attacker has.
//! All integer arithmetic, bits in Q16.

/// Readings a window: 2^10.
pub const WINDOW_LOG2: u32 = 10;
pub const WINDOW: usize = 1 << WINDOW_LOG2;
/// The distances back the repeat guess tries: 2^6.
pub const LAGS: usize = 1 << 6;
/// A quarter of what is measured is credited.
pub const DERATE_LOG2: u32 = 2;

pub struct Estimator {
    prev: u64,
    /// How often each symbol came in this window.
    counts: [u16; 256],
    /// The last `LAGS` symbols, a ring; `head` is where the next goes.
    history: [u8; LAGS],
    head: usize,
    /// How often the symbol `lag + 1` readings back was this one, in this window.
    hits: [u16; LAGS],
    /// Readings in this window so far.
    at: usize,
    /// The first window only fills the history and is never credited.
    warm: bool,
    /// The last whole window's worth, bits a reading in Q16, before the quartering.
    pub last_q16: u32,
    /// The last whole window was one symbol thruout: a dead line.
    pub stuck: bool,
}

impl Estimator {
    pub const fn new() -> Self {
        Self { prev: 0, counts: [0; 256], history: [0; LAGS], head: 0, hits: [0; LAGS], at: 0, warm: false, last_q16: 0, stuck: false }
    }

    /// One reading taken: the credit it closes, bits in Q16 (0 until a window is whole).
    pub fn feed(&mut self, x: u64) -> u64 {
        // WHY wrapping: the symbol is the difference of two readings mod 2^64, of which only the low byte is kept; a counter that wraps is still a difference.
        let symbol = x.wrapping_sub(self.prev) as u8;
        self.prev = x;
        for lag in 0..LAGS {
            // The ring's index: `LAGS` is a power of two, so the mask is the remainder, and head + LAGS - 1 - lag never goes under 0.
            if self.history[(self.head + LAGS - 1 - lag) & (LAGS - 1)] == symbol {
                self.hits[lag] += 1;
            }
        }
        self.history[self.head] = symbol;
        self.head = (self.head + 1) & (LAGS - 1);
        self.counts[symbol as usize] += 1;
        self.at += 1;
        if self.at < WINDOW {
            return 0;
        }
        // The window is whole: the better of the two guesses.
        // WHY max: the estimate is the best guess's hits, which is the largest count; this is the measure itself, not a limit put on a value.
        let common = self.counts.iter().copied().max().unwrap() as u64;
        let repeat = self.hits.iter().copied().max().unwrap() as u64;
        let best = if common > repeat { common } else { repeat };
        self.stuck = common == WINDOW as u64;
        self.last_q16 = bits_q16(best);
        self.counts = [0; 256];
        self.hits = [0; LAGS];
        self.at = 0;
        if !self.warm {
            self.warm = true;
            return 0;
        }
        ((WINDOW as u64) * self.last_q16 as u64) >> DERATE_LOG2
    }
}

/// A window whose best guess hit `hits` of its readings: bits a reading, Q16.
/// The hits are raised to hits + 3 * sqrt(hits) + 1 first: the deviation of a count is at most its root, so this is at least three deviations over what was seen.
fn bits_q16(hits: u64) -> u32 {
    let bound = hits + 3 * isqrt(hits) + 1;
    if bound >= WINDOW as u64 {
        // The guess may be right every time: the window is worth nothing.
        return 0;
    }
    // -log2(bound / WINDOW) = WINDOW_LOG2 - log2(bound); bound is under WINDOW here, so the difference is over 0.
    (WINDOW_LOG2 << 16) - log2_q16(bound)
}

/// The whole part of a root, by the bit at a time: the largest r with r * r <= x.
fn isqrt(x: u64) -> u64 {
    let mut r = 0u64;
    let mut bit = 1u64 << 31;
    while bit != 0 {
        let t = r | bit;
        if t * t <= x {
            r = t;
        }
        bit >>= 1;
    }
    r
}

/// log2(x) in Q16 for x >= 1, rounded down: the whole part from the leading bit, sixteen more bits by squaring.
pub fn log2_q16(x: u64) -> u32 {
    assert!(x != 0, "log2 of 0");
    let lz = x.leading_zeros();
    let whole = 63 - lz;
    // The mantissa in [1, 2) as Q63: the leading bit at bit 63.
    let mut m = (x << lz) as u128;
    let mut frac = 0u32;
    for _ in 0..16 {
        // Squared, a Q126 in [1, 4); back to Q63.
        m = (m * m) >> 63;
        frac <<= 1;
        if m >> 64 != 0 {
            // In [2, 4): this bit of the logarithm is set, and the mantissa halves back into [1, 2).
            frac |= 1;
            m >>= 1;
        }
    }
    (whole << 16) | frac
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logarithm_is_exact_on_powers_of_two_and_close_between() {
        for k in 0..64u32 {
            assert_eq!(log2_q16(1u64 << k), k << 16);
        }
        // log2(3) = 1.5849625..., times 2^16 = 103872.1
        assert_eq!(log2_q16(3), 103872);
        // log2(1000) = 9.9657842..., times 2^16 = 653117.6
        assert_eq!(log2_q16(1000), 653117);
    }

    #[test]
    fn the_root_is_the_largest_whole_one() {
        for x in [0u64, 1, 2, 3, 4, 15, 16, 17, 1023, 1024, 1 << 40, u32::MAX as u64 * u32::MAX as u64] {
            let r = isqrt(x);
            assert!(r * r <= x);
            assert!((r + 1).checked_mul(r + 1).map_or(true, |s| s > x));
        }
    }

    #[test]
    fn a_window_guessed_every_time_is_worth_nothing_and_one_never_guessed_is_worth_most() {
        assert_eq!(bits_q16(WINDOW as u64), 0);
        assert_eq!(bits_q16(WINDOW as u64 - 1), 0);
        // No hit at all: the bound is 1, the whole ten bits (more than a byte holds; a real window of byte symbols cannot get here, its commonest symbol comes at least 4 times).
        assert_eq!(bits_q16(0), WINDOW_LOG2 << 16);
        // Fewer hits never read as less.
        let mut last = u32::MAX;
        for h in 0..=WINDOW as u64 {
            let b = bits_q16(h);
            assert!(b <= last);
            last = b;
        }
    }
}
