//! Universal Patching System (UPS) patch format.

mod codec;
mod error;
mod model;
mod ops;
#[cfg(verus_only)]
pub mod spec;

use vstd::prelude::*;

pub use codec::{decode, encode};
pub use error::PatchError;
pub use model::Patch;
pub use ops::{apply, create};
#[cfg(verus_only)]
pub use ops::{
    lemma_spec_apply_growing_reversible, lemma_spec_apply_reversible, spec_create_size_bound,
    spec_expressible, spec_records_xor_mask,
};

verus! {

/// Wire magic header.
#[expect(
    clippy::byte_char_slices,
    reason = "Verus unfolds array literals element-wise for proofs, unlike *b\"...\""
)]
pub const MAGIC_HEADER: [u8; 4] = [b'U', b'P', b'S', b'1'];

/// Largest representable variable-length integer value (`2^64 - 1`).
pub const MAX_VLV: u64 = u64::MAX;

/// Minimum wire byte length of a valid UPS patch (header + 2 varints + footer).
pub const MIN_PATCH_LEN: usize = 18;

/// Byte length of the three trailing CRC-32 checksums.
pub const FOOTER_LEN: usize = 12;

#[expect(
    clippy::as_conversions,
    reason = "isize::MAX is always non-negative and fits in usize"
)]
pub(super) const fn isize_max_usize() -> (max: usize)
    ensures
        max == isize::MAX,
{
    isize::MAX as usize
}

#[expect(
    clippy::as_conversions,
    reason = "usize widens losslessly to u128 on all Rust targets"
)]
pub(super) const fn usize_to_u128(value: usize) -> (widened: u128)
    ensures
        widened as nat == value as nat,
{
    value as u128
}

}
