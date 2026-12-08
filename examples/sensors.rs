//! Android only: opens every sensor that needs no permission, gathers for a while, and prints what each source measured.
//! Built with `--target aarch64-linux-android --features android`; on any other target it only says so.
//! Numbers as A# (decimal).

#[cfg(all(feature = "android", target_os = "android"))]
fn main() {
    use kohi::{android::Sensors, Pool, State};

    let mut pool = Pool::new("kohi example sensors");
    let Ok(mut sensors) = Sensors::open(&mut pool, None) else {
        println!("the sensor service could not be reached");
        return;
    };
    println!("A#{} sensors open", sensors.sensors());
    let mut events = 0usize;
    // 2^7 polls of up to 2^7 ms each: about 2^14 ms, which at 200 Hz is three windows of a continuous sensor.
    for _ in 0..1 << 7 {
        events += sensors.gather(&mut pool, 1 << 7);
    }
    sensors.close();
    let report = pool.report();
    println!("A#{events} events: A#{} bits from A#{} families", report.bits, report.families);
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
}

#[cfg(not(all(feature = "android", target_os = "android")))]
fn main() {
    println!("this example is for Android: build it with --target aarch64-linux-android --features android");
}
