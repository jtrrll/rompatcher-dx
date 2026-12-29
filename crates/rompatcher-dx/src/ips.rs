//! International Patching System (IPS) patch format.

mod codec;
mod error;
mod model;
mod ops;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
pub use ops::{apply, create};

/// Wire magic header (`"PATCH"`).
pub const MAGIC_HEADER: [u8; 5] = *b"PATCH";

/// Wire end-of-patch sentinel (`"EOF"`).
pub const EOF_MARKER: [u8; 3] = *b"EOF";

/// Numeric value of the `"EOF"` sentinel (`0x454F46`).
pub const EOF_OFFSET: u32 = 0x45_4F46;

/// Largest 24-bit record offset or truncation ceiling (`0xFF_FFFF`).
pub const MAX_OFFSET: u32 = 0xFF_FFFF;

/// Largest 16-bit regular or RLE record length (`0xFFFF`).
pub const MAX_RECORD_LEN: u16 = 0xFFFF;

/// Largest exclusive write end (`MAX_OFFSET + MAX_RECORD_LEN = 0x100_FFFE`).
pub const MAX_END: u32 = 0x100_FFFE;

const REGULAR_HEADER_LEN: usize = 5;

const RLE_RECORD_LEN: usize = 8;
