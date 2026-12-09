# kohi

![kohi](kohi.jpeg)

> *kohi*: Māori. "to gather, to collect."

Randomness gathered from every source a device has, none trusted alone.

Every other way of getting random bytes takes the platform's generator as the truth.
If that generator hands back zeros, or the same bytes on every device of a model, nothing notices: every key is valid, and every key is known.
`kohi` is what you call before you trust the platform's generator, as `nunc` is what you call before you trust the system clock.

## Why every egg

A key is exactly as hard to guess as the randomness it was drawn from, whatever the mathematics on top of it.
A protocol can combine eight key exchanges from four families of mathematics so that an attacker must break all eight, and if every one of the eight keys came out of the same generator, there is one thing to break.

That one thing has broken, more than once, and each time nothing noticed:

- **Debian, 2006 to 2008.** A patch to OpenSSL left the process number as the only input. Every key made on Debian and Ubuntu for two years was one of about 32,768 per kind. Every one of them worked.
- **Android, 2013.** The platform's generator was not seeded properly in some applications. Bitcoin wallets signed with repeated values and were emptied.
- **Routers and embedded devices, 2012.** A survey of the internet's public keys found tens of thousands that shared a prime factor with another device's, because they were made at first power-on, before the device had gathered anything.
- **Dual_EC_DRBG.** A generator that was a published standard, withdrawn after its constants were shown to allow a back door for whoever chose them.

None of these was a failure of cryptography. Each was one source, trusted alone, that was worth less than it claimed.

Mixed thru a hash, sources only add: the result is at least as hard to guess as the best one of them, so a dead or a hostile source takes nothing away.
Each further source is a different thing that has to fail at the same moment: another vendor, another chip, another piece of physics.
The platform's generator, the processor's own, a counter's jitter, an accelerometer's noise floor and a second crystal's drift do not share a bug, and nobody ships a back door in all of them.

## Why every platform

A conversation has two ends, and its secret is drawn at both.
A careful key at one end does not protect a session whose other half came out of a dead generator, so the weakest platform anyone uses sets the floor for everyone who talks to them.

And the platforms that get the least attention are where generators are worst: the cheap device, the first boot, the virtual machine cloned from one image, the operating system whose internals nobody outside can read.
A library that is careful on one platform and falls back to "whatever the system gives" on the rest has moved the single egg, not removed it.

So `kohi` takes whatever each platform has, counts only what it can measure, and says in its report what a draw rested on.
On a platform with little to gather, the report says that too.

## How it works

- **Everything is mixed.** Every reading of every source goes into one BLAKE3 state. A source worth nothing costs nothing in a hash, so nothing is left out.
- **Credit decides when there is enough.** A physical source (a counter's jitter, a sensor's raw word) earns bits by measurement as its readings come: a line that never moves earns nothing, a microphone whose last few bits differ earns a little. A generator earns what its caller claims for it, once, since no measurement can tell a good generator from one seeded with zeros.
- **A draw for a key is refused** until the credit is over the rule's total and comes from enough independent families. Two axes of one accelerometer are one family.
- **A dead source is said.** A constant line reads stuck; a generator that hands out a constant, or the block it handed out before, is dead for the pool's life.
- **Every draw answers a report**: each source, its state, its readings, its credit. A key can carry the record of what it was made from.

## The measure

A reading's symbol is the low byte of its difference from the reading before.
Readings are judged 2^10 at a time by the two guesses an observer makes first: the window's most common symbol, and the symbol seen a fixed distance back, for every distance up to 2^6.
The better guess's hits, raised three deviations, give the chance of guessing a reading; the window is worth -log2 of that a reading, and a quarter of it is credited: a half because a difference of two readings can measure up to twice what a reading holds, a half because the guesses are the cheap ones.
The first window of a source is never credited.

## Use

```rust
use kohi::{jitter, os, Pool, Rule};

let mut pool = Pool::new("my app, device key");
let platform = pool.conditioned("platform generator", "platform", 1 << 8);
let counter = pool.physical("cycle counter", "processor");
let _ = os::feed(&mut pool, platform);
let mut scratch = vec![0u8; 1 << 20];
let mut key = [0u8; 32];
let report = loop {
    jitter::gather(&mut pool, counter, &mut scratch, 1 << 10);
    if let Ok(report) = pool.draw(&mut key, Rule::KEY) {
        break report;
    }
};
```

`draw` is for keys that live long and waits for the rule. `fast` is for what cannot wait (a nonce, a salt) and answers from a pool that has met a rule once.

## Features

- `os` (default): the platform's own generator as one source among the others (`kohi::os`), thru `getrandom`. Without it the crate names no platform.
- `pure`: BLAKE3 in Rust alone, with none of its C or assembly, for a kernel or any build with no C compiler for its target.
- `android`: Android's sensors that need no permission (`kohi::android`), compiled only for `target_os = "android"`.

```toml
kohi = { version = "0.0.1", default-features = false, features = ["pure"] }
```

## Status

Version 0.0.1: the core (`no_std`, the pool, the measure, the rule, the report), the processor's counter on aarch64 and x86_64, and the platform's generator.
Android (the `android` feature, `src/android.rs`): every sensor an application reads with no permission, each axis a source, thru the NDK's C sensor interface at 200 Hz.
It has compiled and linked against the NDK (r25c, API 26) and has never run on a device: no source of it has been measured.
Not yet: sensors on any other platform, the record as a VSF document, an audit of the measure against real sources.
Nothing here has been reviewed by anyone but its authors. Do not rest a key on it yet.

## License

MIT OR Apache-2.0
