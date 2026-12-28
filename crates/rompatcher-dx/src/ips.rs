//! International Patching System (IPS) patch format.

mod codec;
mod error;
mod model;
mod ops;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
pub use ops::{apply, create};

const MAGIC: [u8; 5] = *b"PATCH";

const EOF_MARKER: [u8; 3] = *b"EOF";

const EOF_OFFSET: u32 = 0x45_4F46;

const MAX_OFFSET: u32 = 0xFF_FFFF;

const MAX_RECORD_LEN: u16 = 0xFFFF;

const MAX_END: u32 = 0x100_FFFE;

const REGULAR_HEADER_LEN: usize = 5;

const RLE_RECORD_LEN: usize = 8;
