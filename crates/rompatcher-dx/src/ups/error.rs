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

verus! {

/// Errors produced by UPS decoding, encoding, application, or creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PatchError {
    /// Required output buffer exceeds platform capacity.
    CapacityExceeded,
    /// Input ROM size and CRC-32 match neither the patch's source nor target.
    InputMismatch,
    /// Input is shorter than the minimum UPS length or does not begin with `"UPS1"`.
    InvalidHeader,
    /// Patched output ROM failed its expected CRC-32 check.
    OutputChecksumMismatch {
        /// CRC-32 checksum expected by the patch.
        expected: u32,
        /// CRC-32 checksum computed from the patched output ROM.
        actual: u32,
    },
    /// Patch failed its trailing `patch_crc32` integrity check.
    PatchChecksumMismatch {
        /// CRC-32 checksum stored in the final 4 bytes of the patch.
        expected: u32,
        /// CRC-32 checksum computed over all preceding patch bytes.
        actual: u32,
    },
    /// A decoded XOR record extends past `max(source_size, target_size)`.
    RecordOutOfBounds {
        /// Byte offset in the UPS input where the out-of-bounds record starts.
        offset: usize,
    },
    /// Input ended before a complete variable-length integer or XOR record terminator.
    UnexpectedEof {
        /// Byte offset in the UPS input where truncation occurred.
        offset: usize,
    },
    /// A variable-length integer overflowed `u64::MAX`.
    VarintOverflow {
        /// Byte offset in the UPS input where the overflowing varint starts.
        offset: usize,
    },
}

}

impl Display for PatchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        match *self {
            Self::CapacityExceeded => f.write_str("UPS output exceeds platform capacity"),
            Self::InputMismatch => {
                f.write_str("input ROM size and CRC-32 match neither UPS source nor target")
            }
            Self::InvalidHeader => f.write_str("invalid UPS header: expected \"UPS1\""),
            Self::OutputChecksumMismatch { expected, actual } => write!(
                f,
                "UPS output CRC-32 mismatch: expected {expected:#010X}, got {actual:#010X}"
            ),
            Self::PatchChecksumMismatch { expected, actual } => write!(
                f,
                "UPS patch CRC-32 mismatch: expected {expected:#010X}, got {actual:#010X}"
            ),
            Self::RecordOutOfBounds { offset } => {
                write!(f, "UPS record at byte {offset:#X} exceeds ROM bounds")
            }
            Self::UnexpectedEof { offset } => {
                write!(f, "unexpected end of UPS input at byte {offset:#X}")
            }
            Self::VarintOverflow { offset } => {
                write!(f, "UPS varint at byte {offset:#X} overflows u64")
            }
        }
    }
}

impl Error for PatchError {}
