//! kohi (Māori: to gather): randomness gathered from every source a device has, none trusted alone.
//!
//! Every other way of getting random bytes takes the platform's generator as the truth.
//! If that generator hands back zeros, or the same bytes on every device of a model, nothing notices: every key is valid and every key is known.
//! kohi makes the platform's generator one source among as many as can be reached, hashes all of them together, and says what went in.
//!
//! - **Everything is mixed.** A source that is worth nothing costs nothing in a hash, so nothing is ever left out.
//! - **Credit decides when there is enough.** Each source earns bits: a physical one by measurement as its readings come (`estimate`), a generator by what its caller claims for it, once.
//! - **A draw for a key is refused** until the credit is over the rule's total and comes from enough independent families.
//! - **A dead source is said**, not passed over: a constant line, a generator that repeats itself.
//! - **Every draw answers a report**: each source, its state, its readings, its credit.
//!
//! The core here is `no_std` and names no platform: sources are fed in by whoever holds them.

#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod estimate;
pub mod jitter;
#[cfg(all(feature = "android", target_os = "android"))]
pub mod android;
#[cfg(feature = "os")]
pub mod os;

use alloc::vec::Vec;
use estimate::Estimator;

/// What kind of source this is, which decides how it earns credit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Raw readings of something physical (a counter's jitter, a sensor's word): credited by measurement.
    Physical,
    /// A generator's output (the platform's, a chip's): it looks perfect whatever seeded it, so no measurement says anything; credited what its caller claims, `claim` bits at most, ever.
    Conditioned { claim: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Nothing fed yet.
    Silent,
    Live,
    /// A physical source whose last whole window was one value thruout.
    Stuck,
    /// A generator caught handing out a constant or the block it handed out before: no credit from it again in this pool.
    Dead,
}

/// A source of one pool, as `physical` and `conditioned` answer it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Source(usize);

struct Slot {
    name: &'static str,
    family: &'static str,
    class: Class,
    state: State,
    readings: u64,
    /// Credit not yet spent by a draw, bits in Q16.
    credit_q16: u64,
    estimator: Estimator,
    /// A generator's last block, hashed: the next is compared with it.
    last: [u8; 32],
}

/// What a draw for a key needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rule {
    /// The credit of every source together, bits.
    pub bits: u32,
    /// How many independent families must each hold `each` bits.
    pub families: u32,
    pub each: u32,
}

impl Rule {
    /// For a key that lives long: twice a 256-bit output in all, from two families holding 2^6 bits each.
    /// Two is the least that is not one egg; a caller with more sources asks for more.
    pub const KEY: Rule = Rule { bits: 1 << 9, families: 1 << 1, each: 1 << 6 };
}

/// One source as a report says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub name: &'static str,
    pub family: &'static str,
    pub class: Class,
    pub state: State,
    pub readings: u64,
    /// Credit held when the report was made, whole bits.
    pub bits: u64,
    /// A physical source's last whole window, bits a reading in Q16 as measured (credited at a quarter).
    pub measured_q16: u32,
}

/// What the pool held: at a draw, what the draw rested on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub sources: Vec<Line>,
    pub bits: u64,
    /// Families holding the rule's `each` (the report of no draw counts those holding any).
    pub families: u32,
}

/// A draw refused: the credit is short of the rule. Nothing was drawn and nothing spent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short {
    pub rule: Rule,
    pub report: Report,
}

/// `fast` before any `draw` succeeded: the pool has never held enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unseeded;

pub struct Pool {
    hasher: blake3::Hasher,
    slots: Vec<Slot>,
    seeded: bool,
}

/// The least block a generator's constant output is judged on, bytes: 2^3 equal bytes come by chance once in 2^56.
const CONSTANT_LEAST: usize = 1 << 3;

impl Pool {
    /// A pool for one purpose: `context` says which (an application's name and what it draws for), so two pools fed the same never answer the same.
    pub fn new(context: &str) -> Self {
        Self { hasher: blake3::Hasher::new_derive_key(context), slots: Vec::new(), seeded: false }
    }

    /// A physical source. `family` names what it shares its noise with: two axes of one accelerometer are one family, an accelerometer and the cycle counter are two.
    pub fn physical(&mut self, name: &'static str, family: &'static str) -> Source {
        self.add(name, family, Class::Physical)
    }

    /// A generator, taken to hold `claim` bits at most however much it is read.
    pub fn conditioned(&mut self, name: &'static str, family: &'static str, claim: u32) -> Source {
        self.add(name, family, Class::Conditioned { claim })
    }

    fn add(&mut self, name: &'static str, family: &'static str, class: Class) -> Source {
        self.slots.push(Slot { name, family, class, state: State::Silent, readings: 0, credit_q16: 0, estimator: Estimator::new(), last: [0; 32] });
        Source(self.slots.len() - 1)
    }

    /// One reading of a physical source: mixed whole, credited by what its window measures.
    pub fn sample(&mut self, source: Source, reading: u64) {
        let slot = &mut self.slots[source.0];
        assert!(slot.class == Class::Physical, "kohi: {} is a generator: feed it with `block`", slot.name);
        self.hasher.update(&[0]);
        self.hasher.update(&(source.0 as u64).to_le_bytes());
        self.hasher.update(&reading.to_le_bytes());
        slot.readings += 1;
        slot.credit_q16 += slot.estimator.feed(reading);
        slot.state = if slot.estimator.stuck { State::Stuck } else { State::Live };
    }

    /// A block of a generator's output: mixed whole, credited eight bits a byte up to the source's claim.
    /// A constant block, or the block that came before, marks the source dead.
    pub fn block(&mut self, source: Source, bytes: &[u8]) {
        let slot = &mut self.slots[source.0];
        let Class::Conditioned { claim } = slot.class else { panic!("kohi: {} is physical: feed it with `sample`", slot.name) };
        self.hasher.update(&[1]);
        self.hasher.update(&(source.0 as u64).to_le_bytes());
        self.hasher.update(&(bytes.len() as u64).to_le_bytes());
        self.hasher.update(bytes);
        if bytes.is_empty() {
            return;
        }
        let digest = *blake3::hash(bytes).as_bytes();
        let constant = bytes.len() >= CONSTANT_LEAST && bytes.iter().all(|&b| b == bytes[0]);
        let repeated = slot.readings != 0 && digest == slot.last;
        slot.last = digest;
        slot.readings += 1;
        if constant || repeated || slot.state == State::Dead {
            slot.state = State::Dead;
            slot.credit_q16 = 0;
            return;
        }
        slot.state = State::Live;
        let held = slot.credit_q16 + ((bytes.len() as u64) << 19);
        let most = (claim as u64) << 16;
        // WHY the cap: a generator's output holds no more than what seeded it, which nobody outside can measure; the claim is the most this pool ever takes it to hold, set by the caller.
        slot.credit_q16 = if held > most { most } else { held };
    }

    /// Anything else, mixed and never credited: a beacon off the network, a device's serial, the time.
    pub fn mix(&mut self, bytes: &[u8]) {
        self.hasher.update(&[2]);
        self.hasher.update(&(bytes.len() as u64).to_le_bytes());
        self.hasher.update(bytes);
    }

    /// What the pool holds now.
    pub fn report(&self) -> Report {
        self.report_for(1)
    }

    fn report_for(&self, each: u32) -> Report {
        let sources: Vec<Line> = self.slots.iter().map(|s| Line { name: s.name, family: s.family, class: s.class, state: s.state, readings: s.readings, bits: s.credit_q16 >> 16, measured_q16: s.estimator.last_q16 }).collect();
        let bits = self.slots.iter().map(|s| s.credit_q16).sum::<u64>() >> 16;
        // A family is counted at its first source, with every source of its name summed.
        let mut families = 0;
        for (i, s) in self.slots.iter().enumerate() {
            if self.slots[..i].iter().any(|e| e.family == s.family) {
                continue;
            }
            let held = self.slots.iter().filter(|e| e.family == s.family).map(|e| e.credit_q16).sum::<u64>() >> 16;
            if held >= each as u64 {
                families += 1;
            }
        }
        Report { sources, bits, families }
    }

    /// Bytes for a key: `out` filled when the pool holds what `rule` asks, and the report of what it rested on; refused whole otherwise.
    /// A draw spends the pool's credit: the next waits for as much again.
    pub fn draw(&mut self, out: &mut [u8], rule: Rule) -> Result<Report, Short> {
        let report = self.report_for(rule.each);
        if report.bits < rule.bits as u64 || report.families < rule.families {
            return Err(Short { rule, report });
        }
        self.squeeze(out);
        for s in &mut self.slots {
            s.credit_q16 = 0;
        }
        self.seeded = true;
        Ok(report)
    }

    /// Bytes for what cannot wait (a nonce, a salt): from a pool that has met a rule once, with everything fed since mixed in.
    pub fn fast(&mut self, out: &mut [u8]) -> Result<(), Unseeded> {
        if !self.seeded {
            return Err(Unseeded);
        }
        self.squeeze(out);
        Ok(())
    }

    /// The pool's state read out: its first 32 bytes become the next state's key and are never answered, the rest fills `out`.
    /// So what was answered says nothing of what was answered before it or will be after.
    fn squeeze(&mut self, out: &mut [u8]) {
        let mut reader = self.hasher.finalize_xof();
        let mut key = [0u8; 32];
        reader.fill(&mut key);
        reader.fill(out);
        self.hasher = blake3::Hasher::new_keyed(&key);
        key = [0; 32];
        core::hint::black_box(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use estimate::WINDOW;

    /// A test's stand-in for noise (xorshift64): not a source, only something no window can guess.
    struct Noise(u64);
    impl Noise {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    fn bits_of(pool: &Pool, s: Source) -> u64 {
        pool.report().sources[s.0].bits
    }

    #[test]
    fn a_line_that_never_moves_earns_nothing_and_reads_stuck() {
        let mut p = Pool::new("test");
        let s = p.physical("dead line", "a");
        for _ in 0..WINDOW * 8 {
            p.sample(s, 0);
        }
        assert_eq!(bits_of(&p, s), 0);
        assert_eq!(p.report().sources[0].state, State::Stuck);
    }

    #[test]
    fn a_counter_that_only_counts_earns_nothing() {
        let mut p = Pool::new("test");
        let s = p.physical("ramp", "a");
        for i in 0..(WINDOW * 8) as u64 {
            p.sample(s, i * 37);
        }
        assert_eq!(bits_of(&p, s), 0);
    }

    #[test]
    fn a_hum_earns_nothing_however_busy_it_looks() {
        // A drift with a pattern of period 5 over it: the symbols are many, and each is the one five back.
        let mut p = Pool::new("test");
        let s = p.physical("hum", "a");
        let wave = [3u64, 141, 59, 26, 200];
        for i in 0..(WINDOW * 8) as u64 {
            p.sample(s, i * 1000 + wave[(i % 5) as usize]);
        }
        assert_eq!(bits_of(&p, s), 0);
    }

    #[test]
    fn noise_in_the_whole_byte_earns_some_bits_a_reading_and_never_the_byte() {
        let mut p = Pool::new("test");
        let s = p.physical("noise", "a");
        let mut n = Noise(0x9E37_79B9_7F4A_7C15);
        let windows = 8u64;
        for _ in 0..WINDOW as u64 * windows {
            p.sample(s, n.next());
        }
        // The first window is not credited.
        let per_q16 = (bits_of(&p, s) << 16) / (WINDOW as u64 * (windows - 1));
        assert!(per_q16 > 1 << 16, "{per_q16}");
        assert!(per_q16 < 2 << 16, "{per_q16}");
    }

    #[test]
    fn noise_in_one_bit_earns_under_a_quarter_of_a_bit() {
        let mut p = Pool::new("test");
        let s = p.physical("one bit", "a");
        let mut n = Noise(0xD1B5_4A32_D192_ED03);
        let windows = 8u64;
        for _ in 0..WINDOW as u64 * windows {
            p.sample(s, n.next() & 1);
        }
        let per_q16 = (bits_of(&p, s) << 16) / (WINDOW as u64 * (windows - 1));
        assert!(per_q16 > 0);
        assert!(per_q16 < 1 << 14, "{per_q16}");
    }

    #[test]
    fn a_lopsided_source_is_never_credited_over_what_a_reading_holds() {
        // A bit that is 1 nine times in ten holds -log2(0.9) = 0.152 bits a reading, 9961 in Q16.
        // Its difference is 0 only 82 times in a hundred, which alone would measure near twice that: the quartering keeps the credit under what is there.
        let mut p = Pool::new("test");
        let s = p.physical("lopsided", "a");
        let mut n = Noise(0x0123_4567_89AB_CDEF);
        let windows = 64u64;
        for _ in 0..WINDOW as u64 * windows {
            p.sample(s, (n.next() % 10 != 0) as u64);
        }
        let per_q16 = (bits_of(&p, s) << 16) / (WINDOW as u64 * (windows - 1));
        assert!(per_q16 < 9961, "{per_q16}");
    }

    #[test]
    fn a_generator_is_credited_its_claim_and_no_more() {
        let mut p = Pool::new("test");
        let s = p.conditioned("os", "os", 1 << 8);
        let mut n = Noise(7);
        for _ in 0..64 {
            let mut b = [0u8; 64];
            b.chunks_mut(8).for_each(|c| c.copy_from_slice(&n.next().to_le_bytes()));
            p.block(s, &b);
        }
        assert_eq!(bits_of(&p, s), 1 << 8);
    }

    #[test]
    fn a_generator_handing_out_zeros_is_dead() {
        let mut p = Pool::new("test");
        let s = p.conditioned("os", "os", 1 << 8);
        p.block(s, &[0u8; 64]);
        assert_eq!(p.report().sources[0].state, State::Dead);
        assert_eq!(bits_of(&p, s), 0);
    }

    #[test]
    fn a_generator_that_repeats_itself_is_dead_and_stays_dead() {
        let mut p = Pool::new("test");
        let s = p.conditioned("os", "os", 1 << 8);
        let mut b = [0u8; 32];
        b.iter_mut().enumerate().for_each(|(i, x)| *x = (i * 37 + 11) as u8);
        p.block(s, &b);
        assert_eq!(p.report().sources[0].state, State::Live);
        p.block(s, &b);
        assert_eq!(p.report().sources[0].state, State::Dead);
        assert_eq!(bits_of(&p, s), 0);
        // A fresh-looking block after does not bring it back.
        b[0] ^= 1;
        p.block(s, &b);
        assert_eq!(p.report().sources[0].state, State::Dead);
        assert_eq!(bits_of(&p, s), 0);
    }

    /// A pool with a generator at its claim and a physical source fed `windows` of noise.
    fn filled(context: &str, windows: usize) -> (Pool, Source, Source) {
        let mut p = Pool::new(context);
        let os = p.conditioned("os", "os", 1 << 8);
        let j = p.physical("jitter", "cpu");
        let mut n = Noise(0xABCD_EF01_2345_6789);
        let mut b = [0u8; 32];
        b.chunks_mut(8).for_each(|c| c.copy_from_slice(&n.next().to_le_bytes()));
        p.block(os, &b);
        for _ in 0..WINDOW * windows {
            p.sample(j, n.next());
        }
        (p, os, j)
    }

    #[test]
    fn a_draw_is_refused_whole_until_the_rule_is_met_and_says_what_it_held() {
        let (mut p, _, _) = filled("test", 1);
        let mut out = [0u8; 32];
        let short = p.draw(&mut out, Rule::KEY).unwrap_err();
        assert_eq!(out, [0u8; 32]);
        // The generator alone: its 2^8 bits, one family.
        assert_eq!(short.report.bits, 1 << 8);
        assert_eq!(short.report.families, 1);
        assert_eq!(short.rule, Rule::KEY);
    }

    #[test]
    fn one_family_is_one_egg_however_many_sources_it_has() {
        let mut p = Pool::new("test");
        let x = p.physical("accelerometer x", "accelerometer");
        let y = p.physical("accelerometer y", "accelerometer");
        let mut n = Noise(99);
        for _ in 0..WINDOW * 4 {
            p.sample(x, n.next());
            p.sample(y, n.next());
        }
        let mut out = [0u8; 32];
        let short = p.draw(&mut out, Rule::KEY).unwrap_err();
        assert!(short.report.bits >= 1 << 9);
        assert_eq!(short.report.families, 1);
    }

    #[test]
    fn a_dead_generator_does_not_count_and_the_rest_can_still_carry_a_draw() {
        let mut p = Pool::new("test");
        let os = p.conditioned("os", "os", 1 << 8);
        let j = p.physical("jitter", "cpu");
        let a = p.physical("accelerometer", "accelerometer");
        p.block(os, &[0u8; 64]);
        let mut n = Noise(5);
        for _ in 0..WINDOW * 4 {
            p.sample(j, n.next());
            p.sample(a, n.next());
        }
        let mut out = [0u8; 32];
        let report = p.draw(&mut out, Rule::KEY).unwrap();
        assert_eq!(report.sources[os.0].state, State::Dead);
        assert_eq!(report.sources[os.0].bits, 0);
        assert_eq!(report.families, 2);
        assert_ne!(out, [0u8; 32]);
    }

    #[test]
    fn a_draw_spends_the_credit_and_no_two_answers_are_alike() {
        let (mut p, _, _) = filled("test", 4);
        let (mut a, mut b, mut c) = ([0u8; 64], [0u8; 64], [0u8; 64]);
        p.draw(&mut a, Rule::KEY).unwrap();
        assert_eq!(p.report().bits, 0);
        assert!(p.draw(&mut b, Rule::KEY).is_err());
        p.fast(&mut b).unwrap();
        p.fast(&mut c).unwrap();
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(a, c);
    }

    #[test]
    fn fast_is_refused_before_any_draw() {
        let (mut p, _, _) = filled("test", 4);
        let mut out = [0u8; 16];
        assert_eq!(p.fast(&mut out), Err(Unseeded));
        assert_eq!(out, [0u8; 16]);
    }

    #[test]
    fn the_same_feed_answers_the_same_and_another_context_does_not() {
        let mut outs = [[0u8; 32]; 3];
        for (k, context) in ["one", "one", "two"].into_iter().enumerate() {
            let (mut p, _, _) = filled(context, 4);
            p.draw(&mut outs[k], Rule::KEY).unwrap();
        }
        assert_eq!(outs[0], outs[1]);
        assert_ne!(outs[0], outs[2]);
    }

    #[test]
    fn what_is_only_mixed_changes_the_answer_and_earns_nothing() {
        let (mut p, _, _) = filled("test", 4);
        let (mut q, _, _) = filled("test", 4);
        q.mix(b"a beacon");
        assert_eq!(p.report(), q.report());
        let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
        p.draw(&mut a, Rule::KEY).unwrap();
        q.draw(&mut b, Rule::KEY).unwrap();
        assert_ne!(a, b);
    }
}
