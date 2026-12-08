//! The platform's own generator as one source: a generator, so credited by claim and watched for a constant or a repeat (`Pool::block`).
//! What it rests on cannot be seen from here, which is why no key rests on it alone.

use crate::{Pool, Source};

/// The platform's generator could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread;

/// One block of 2^6 bytes from the platform's generator into `source`.
pub fn feed(pool: &mut Pool, source: Source) -> Result<(), Unread> {
    let mut block = [0u8; 1 << 6];
    getrandom::getrandom(&mut block).map_err(|_| Unread)?;
    pool.block(source, &block);
    Ok(())
}
