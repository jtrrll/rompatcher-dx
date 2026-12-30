#![cfg_attr(
    verus_only,
    expect(
        missing_docs,
        reason = "Verus generates undocumented enum accessor methods for PatchError"
    )
)]

use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};

use vstd::prelude::verus;

use super::{MAX_END, MAX_OFFSET};

verus! {

/// Errors produced by IPS decoding, encoding, application, or creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PatchError {
    /// Required output buffer exceeds platform capacity.
    CapacityExceeded,
    /// Target ROM differs from source ROM (or extends past it) at an index `>= MAX_END`.
    HighOffsetMismatch {
        /// First byte offset `>= MAX_END` where `source` and `target` disagree.
        offset: usize,
    },
    /// Input is shorter than 5 bytes or does not begin with `"PATCH"`.
    InvalidHeader,
    /// Target ROM is shorter than source ROM and exceeds `MAX_OFFSET`.
    TargetTooLargeToShrink {
        /// Target ROM byte length that cannot be encoded in the 24-bit truncation trailer.
        target_len: usize,
    },
    /// Input ended before a complete record or `"EOF"` marker was read.
    UnexpectedEof {
        /// Byte offset in the IPS input where truncation occurred.
        offset: usize,
    },
    /// A run-length encoded record specified a zero repetition count.
    ZeroRunLength {
        /// 24-bit ROM offset of the zero-length run-length encoded record.
        offset: usize,
    },
}

}

impl Display for PatchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        match *self {
            Self::CapacityExceeded => f.write_str("IPS output exceeds platform capacity"),
            Self::HighOffsetMismatch { offset } => write!(
                f,
                "target ROM differs from or extends beyond source ROM at offset {offset:#X} (>= {MAX_END:#X})"
            ),
            Self::InvalidHeader => f.write_str("invalid IPS header: expected \"PATCH\""),
            Self::TargetTooLargeToShrink { target_len } => write!(
                f,
                "cannot shrink ROM to target length {target_len:#X} (exceeds {MAX_OFFSET:#X})"
            ),
            Self::UnexpectedEof { offset } => {
                write!(f, "unexpected end of IPS input at byte {offset:#X}")
            }
            Self::ZeroRunLength { offset } => write!(
                f,
                "IPS run-length encoded record at offset {offset:#X} has zero length"
            ),
        }
    }
}

impl Error for PatchError {}
