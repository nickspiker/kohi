//! The processor's own counter as a physical source: how long a little work took, read in the counter's ticks.
//! What varies is the machine's state nobody chose: caches, interrupts, the other cores, the clock's phase against the counter's.
//! It earns only what its windows measure (`estimate`), like every physical source.

use crate::{Pool, Source};

/// The counter now.
#[cfg(target_arch = "aarch64")]
pub fn counter() -> u64 {
    let v: u64;
    // SAFETY: CNTVCT_EL0 is the virtual counter, readable at EL0 on every platform this builds for and at every higher level; the read has no effect.
    unsafe { core::arch::asm!("mrs {v}, cntvct_el0", v = out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}

/// The counter now.
#[cfg(target_arch = "x86_64")]
pub fn counter() -> u64 {
    // SAFETY: RDTSC is in every x86_64 processor and has no effect but the read.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// `readings` of the counter into `source`, a pass of loads and stores over `scratch` between each: the work whose time is read.
/// `scratch` is the caller's, of a power of two bytes, large enough to leave the first cache (2^16 or more) for the spread of times to be wide.
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
pub fn gather(pool: &mut Pool, source: Source, scratch: &mut [u8], readings: usize) {
    assert!(scratch.len().is_power_of_two(), "kohi: the jitter's scratch is a power of two bytes");
    let mask = scratch.len() - 1;
    let mut at = counter() as usize;
    for _ in 0..readings {
        for _ in 0..1 << 5 {
            // Where the next touch lands depends on the counter's last value, so the pattern of misses is not the same twice.
            // WHY wrapping: this is a step thru the scratch mod its size, an index scrambler, and the mask keeps it inside.
            at = at.wrapping_mul(0x9E37_79B9).wrapping_add(counter() as usize) & mask;
            scratch[at] = scratch[at].wrapping_add(1);
        }
        pool.sample(source, counter());
    }
}
