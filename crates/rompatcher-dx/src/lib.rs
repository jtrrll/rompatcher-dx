//! A ROM patching library.

#![forbid(unsafe_code)]

#[cfg(test)]
use proptest as _;
use vstd as _;

mod crc32;
pub mod ips;
pub mod ups;
mod vlv;
