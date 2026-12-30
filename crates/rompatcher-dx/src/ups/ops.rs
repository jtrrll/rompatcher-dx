use crate::crc32::crc32;

use super::codec::encode;
use super::error::PatchError;
use super::model::{Patch, Record};

/// Applies a well-formed UPS patch to an input ROM in either the forward or reverse direction.
///
/// # Errors
///
/// Returns [`PatchError::InputMismatch`] if `input` matches neither source nor target,
/// [`PatchError::CapacityExceeded`] if the output length exceeds `isize::MAX`, or
/// [`PatchError::OutputChecksumMismatch`] if the patched output fails its CRC-32 check.
pub fn apply(input: &[u8], patch: &Patch) -> Result<Vec<u8>, PatchError> {
    let Ok(input_len) = u64::try_from(input.len()) else {
        return Err(PatchError::InputMismatch);
    };
    let input_crc = crc32(input);
    let (output_size_u64, expected_crc) =
        if input_len == patch.source_size() && input_crc == patch.source_crc32() {
            (patch.target_size(), patch.target_crc32())
        } else if input_len == patch.target_size() && input_crc == patch.target_crc32() {
            (patch.source_size(), patch.source_crc32())
        } else {
            return Err(PatchError::InputMismatch);
        };

    let Ok(output_size) = usize::try_from(output_size_u64) else {
        return Err(PatchError::CapacityExceeded);
    };
    if output_size > isize_max_usize() {
        return Err(PatchError::CapacityExceeded);
    }

    let copy_len = input.len().min(output_size);
    let mut output = Vec::with_capacity(output_size);
    #[expect(clippy::indexing_slicing, reason = "copy_len <= input.len()")]
    output.extend_from_slice(&input[..copy_len]);
    output.resize(output_size, 0);

    let output_len_u128 = usize_to_u128(output.len());
    let mut pos: u128 = 0;
    for record in patch.records() {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "well-formed record cursor stays within u64::MAX + 1 < u128::MAX"
        )]
        let mut write_pos = pos + u128::from(record.skip());
        for &xor_byte in record.xor_bytes() {
            if write_pos < output_len_u128 {
                #[expect(
                    clippy::as_conversions,
                    reason = "write_pos < output.len() <= usize::MAX"
                )]
                let out_idx = write_pos as usize;
                #[expect(clippy::indexing_slicing, reason = "out_idx < output.len()")]
                {
                    output[out_idx] ^= xor_byte;
                }
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "write_pos < max_size <= u64::MAX"
            )]
            {
                write_pos += 1;
            }
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "write_pos <= u64::MAX so +1 fits in u128"
        )]
        {
            pos = write_pos + 1;
        }
    }

    let actual_crc = crc32(&output);
    if actual_crc != expected_crc {
        return Err(PatchError::OutputChecksumMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }
    Ok(output)
}

/// Creates a minimal reversible UPS patch transforming `source` into `target` (and vice versa).
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if either ROM exceeds `MAX_VLV` or the
/// encoded patch exceeds `isize::MAX`.
pub fn create(source: &[u8], target: &[u8]) -> Result<Vec<u8>, PatchError> {
    let Ok(source_size) = u64::try_from(source.len()) else {
        return Err(PatchError::CapacityExceeded);
    };
    let Ok(target_size) = u64::try_from(target.len()) else {
        return Err(PatchError::CapacityExceeded);
    };

    let max_size = source.len().max(target.len());
    let max_size_u128 = usize_to_u128(max_size);
    let mut records = Vec::new();
    let mut cursor: u128 = 0;

    while cursor < max_size_u128 {
        #[expect(clippy::as_conversions, reason = "cursor < max_size <= usize::MAX")]
        let start_from = cursor as usize;
        let mut start = start_from;
        while start < max_size && pad_byte(source, start) == pad_byte(target, start) {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "start < max_size <= usize::MAX"
            )]
            {
                start += 1;
            }
        }
        if start == max_size {
            break;
        }

        #[expect(
            clippy::arithmetic_side_effects,
            clippy::as_conversions,
            reason = "start_from <= start < max_size <= u64::MAX"
        )]
        let skip = (start - start_from) as u64;
        let mut xor_bytes = Vec::new();
        let mut end = start;
        while end < max_size && pad_byte(source, end) != pad_byte(target, end) {
            xor_bytes.push(pad_byte(source, end) ^ pad_byte(target, end));
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "end < max_size <= usize::MAX"
            )]
            {
                end += 1;
            }
        }

        records.push(Record::new(skip, xor_bytes));
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "end <= u64::MAX so +1 fits in u128"
        )]
        {
            cursor = usize_to_u128(end) + 1;
        }
    }

    let patch = Patch::new(
        source_size,
        target_size,
        records,
        crc32(source),
        crc32(target),
    );
    encode(&patch)
}

#[expect(
    clippy::as_conversions,
    reason = "isize::MAX is always non-negative and fits in usize"
)]
const fn isize_max_usize() -> usize {
    isize::MAX as usize
}

const fn pad_byte(bytes: &[u8], idx: usize) -> u8 {
    if idx < bytes.len() {
        #[expect(clippy::indexing_slicing, reason = "idx < bytes.len()")]
        bytes[idx]
    } else {
        0
    }
}

#[expect(
    clippy::as_conversions,
    reason = "usize widens losslessly to u128 on all Rust targets"
)]
const fn usize_to_u128(value: usize) -> u128 {
    value as u128
}
