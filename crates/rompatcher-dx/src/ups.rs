//! UPS (Universal Patching System) format support.

mod codec;
mod error;
mod model;
mod ops;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
pub use ops::{apply, create};

/// Fixed 4-byte UPS header (`"UPS1"`).
pub const MAGIC_HEADER: [u8; 4] = *b"UPS1";

/// Largest representable variable-length integer value (`2^64 - 1`).
pub const MAX_VLV: u64 = u64::MAX;

/// Minimum wire length of a valid UPS patch in bytes (`4 + 1 + 1 + 12 = 18`).
pub const MIN_PATCH_LEN: usize = 18;
