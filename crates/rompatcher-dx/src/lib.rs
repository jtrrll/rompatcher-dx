//! A ROM patching library.

#![forbid(unsafe_code)]

#[cfg(test)]
use proptest as _;
use vstd as _;

pub mod ips;
