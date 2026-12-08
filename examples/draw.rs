//! One key drawn on this machine from what it has with no permission asked: the platform's generator and the processor's counter.
//! Prints what the draw rested on. Numbers as G# (hex) and A# (decimal).

use kohi::{jitter, os, Pool, Rule, State};

fn main() {
    let mut pool = Pool::new("kohi example draw");
    let os_source = pool.conditioned("platform generator", "platform", 1 << 8);
    let jitter_source = pool.physical("cycle counter", "processor");
    if os::feed(&mut pool, os_source).is_err() {
        println!("the platform's generator could not be read; going on without it");
    }
    let mut scratch = vec![0u8; 1 << 20];
    let mut key = [0u8; 32];
    let mut rounds = 0u32;
    let report = loop {
        jitter::gather(&mut pool, jitter_source, &mut scratch, 1 << 10);
        rounds += 1;
        match pool.draw(&mut key, Rule::KEY) {
            Ok(report) => break report,
            Err(short) if rounds == 1 << 10 => {
                println!("refused after A#{rounds} rounds: A#{} bits from A#{} families", short.report.bits, short.report.families);
                return;
            }
            Err(_) => {}
        }
    };
    println!("drawn after A#{rounds} rounds of the counter: A#{} bits from A#{} families", report.bits, report.families);
    for line in &report.sources {
        let state = match line.state {
            State::Silent => "silent",
            State::Live => "live",
            State::Stuck => "stuck",
            State::Dead => "dead",
        };
        // The measured worth in thousandths of a bit a reading, for reading by eye.
        let milli = (line.measured_q16 as u64 * 1000) >> 16;
        println!("  {} ({}): {state}, A#{} readings, A#{} bits held, last window A#{milli} thousandths of a bit a reading", line.name, line.family, line.readings, line.bits);
    }
    // The key itself is not printed: only that it is not the empty one.
    println!("key: 32 bytes, all zero: {}", key == [0u8; 32]);
}
