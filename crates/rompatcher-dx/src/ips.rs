//! International Patching System (IPS) patch format.

mod codec;
mod error;
mod model;
mod ops;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
pub use ops::{apply, create};

#[expect(dead_code, reason = "used once IPS codec is implemented")]
const MAGIC: [u8; 5] = *b"PATCH";

#[expect(dead_code, reason = "used once IPS codec is implemented")]
const EOF_MARKER: [u8; 3] = *b"EOF";

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
const EOF_OFFSET: u32 = 0x45_4F46;

const MAX_OFFSET: u32 = 0xFF_FFFF;

const MAX_RECORD_LEN: u16 = 0xFFFF;

const MAX_END: u32 = 0x100_FFFE;
