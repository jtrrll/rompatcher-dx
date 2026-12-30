//! International Patching System (IPS) patch format.

mod codec;
mod error;
mod model;
mod ops;
#[cfg(verus_only)]
pub mod spec;

use vstd::prelude::verus;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
#[cfg(verus_only)]
pub use ops::spec_expressible;
pub use ops::{apply, create};

verus! {

/// Wire magic header.
pub const MAGIC_HEADER: [u8; 5] = *b"PATCH";

/// Wire end-of-patch sentinel.
#[expect(
    clippy::byte_char_slices,
    reason = "Verus unfolds array literals element-wise for proofs, unlike *b\"...\""
)]
pub const EOF_MARKER: [u8; 3] = [b'E', b'O', b'F'];

/// Numeric value of the EOF sentinel.
pub const EOF_OFFSET: u32 = 0x45_4F46;

/// Largest 24-bit record offset or truncation ceiling.
pub const MAX_OFFSET: u32 = 0xFF_FFFF;

/// Largest 16-bit regular or RLE record length.
pub const MAX_RECORD_LEN: u16 = 0xFFFF;

/// Largest exclusive write end (`MAX_OFFSET + MAX_RECORD_LEN`).
pub const MAX_END: u32 = 0x100_FFFE;

const REGULAR_HEADER_LEN: usize = 5;

const RLE_RECORD_LEN: usize = 8;

}
