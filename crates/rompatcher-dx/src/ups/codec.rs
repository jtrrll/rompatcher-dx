use crate::crc32::crc32;
use crate::vlv::{VlvError, decode_vlv, encode_vlv, vlv_encoded_len};

use super::error::PatchError;
use super::model::{Patch, Record};
use super::{MAGIC_HEADER, MIN_PATCH_LEN};

const CRC_LEN: usize = 4;

const FOOTER_LEN: usize = 12;

const HEADER_LEN: usize = 4;

const TERMINATOR_LEN: usize = 1;

impl TryFrom<&[u8]> for Patch {
    type Error = PatchError;

    fn try_from(raw: &[u8]) -> Result<Self, Self::Error> {
        decode(raw)
    }
}

impl TryFrom<&Patch> for Vec<u8> {
    type Error = PatchError;

    fn try_from(patch: &Patch) -> Result<Self, Self::Error> {
        encode(patch)
    }
}

impl TryFrom<Patch> for Vec<u8> {
    type Error = PatchError;

    fn try_from(patch: Patch) -> Result<Self, Self::Error> {
        encode(&patch)
    }
}

fn check_record_bounds(pos_rom: u128, skip: u64, xor_len: usize, max_size: u64) -> Option<u128> {
    let max_size_u128 = u128::from(max_size);
    let remaining_after_pos = max_size_u128.checked_sub(pos_rom)?;
    let skip_u128 = u128::from(skip);
    if remaining_after_pos == 0 || skip_u128 >= remaining_after_pos {
        return None;
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "pos_rom + skip_u128 < max_size_u128 <= u64::MAX"
    )]
    let start_rom = pos_rom + skip_u128;
    #[expect(clippy::arithmetic_side_effects, reason = "start_rom < max_size_u128")]
    let remaining_after_start = max_size_u128 - start_rom;
    let xor_len_u128 = usize_to_u128(xor_len);
    if xor_len_u128 > remaining_after_start {
        return None;
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "start_rom + xor_len_u128 <= u64::MAX so +1 fits in u128"
    )]
    Some(start_rom + xor_len_u128 + 1)
}

/// Decodes a UPS patch from raw bytes.
///
/// # Errors
///
/// Returns a [`PatchError`] if the header, `patch_crc32`, variable-length integers,
/// record terminators, or record bounds are invalid.
pub fn decode(raw: &[u8]) -> Result<Patch, PatchError> {
    if raw.len() < MIN_PATCH_LEN || !raw.starts_with(&MAGIC_HEADER) {
        return Err(PatchError::InvalidHeader);
    }

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "raw.len() >= MIN_PATCH_LEN == 18 > FOOTER_LEN == 12 > CRC_LEN == 4"
    )]
    let (body_end, patch_crc_offset) = (raw.len() - FOOTER_LEN, raw.len() - CRC_LEN);

    let expected_patch_crc = read_u32_le(raw, patch_crc_offset);
    #[expect(clippy::indexing_slicing, reason = "patch_crc_offset <= raw.len()")]
    let actual_patch_crc = crc32(&raw[..patch_crc_offset]);
    if actual_patch_crc != expected_patch_crc {
        return Err(PatchError::PatchChecksumMismatch {
            expected: expected_patch_crc,
            actual: actual_patch_crc,
        });
    }

    let (source_size, pos_after_source) =
        decode_vlv(raw, HEADER_LEN, body_end).map_err(|err| map_vlv_error(err, HEADER_LEN))?;
    let (target_size, pos_after_target) = decode_vlv(raw, pos_after_source, body_end)
        .map_err(|err| map_vlv_error(err, pos_after_source))?;

    let max_size = source_size.max(target_size);
    let records = decode_records(raw, pos_after_target, body_end, max_size)?;

    let source_crc32 = read_u32_le(raw, body_end);
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "body_end + CRC_LEN == raw.len() - 8 < raw.len()"
    )]
    let target_crc32 = read_u32_le(raw, body_end + CRC_LEN);

    Ok(Patch::new(
        source_size,
        target_size,
        records,
        source_crc32,
        target_crc32,
    ))
}

fn decode_records(
    raw: &[u8],
    start: usize,
    body_end: usize,
    max_size: u64,
) -> Result<Vec<Record>, PatchError> {
    let mut records = Vec::new();
    let mut pos_raw = start;
    let mut pos_rom: u128 = 0;

    while pos_raw < body_end {
        let (skip, xor_start) =
            decode_vlv(raw, pos_raw, body_end).map_err(|err| map_vlv_error(err, pos_raw))?;

        let mut scan = xor_start;
        #[expect(clippy::indexing_slicing, reason = "scan < body_end <= raw.len()")]
        while scan < body_end && raw[scan] != 0 {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "scan < body_end <= usize::MAX"
            )]
            {
                scan += 1;
            }
        }
        if scan == body_end {
            return Err(PatchError::UnexpectedEof { offset: body_end });
        }

        #[expect(
            clippy::indexing_slicing,
            reason = "xor_start <= scan < body_end <= raw.len()"
        )]
        let xor_slice = &raw[xor_start..scan];
        let Some(next_pos_rom) = check_record_bounds(pos_rom, skip, xor_slice.len(), max_size)
        else {
            return Err(PatchError::RecordOutOfBounds { offset: pos_raw });
        };

        #[expect(
            clippy::arithmetic_side_effects,
            reason = "scan < body_end <= usize::MAX"
        )]
        let next_pos_raw = scan + TERMINATOR_LEN;
        records.push(Record::new(skip, xor_slice.to_vec()));
        pos_raw = next_pos_raw;
        pos_rom = next_pos_rom;
    }

    Ok(records)
}

/// Encodes a well-formed UPS patch to wire bytes.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the encoded byte length exceeds `isize::MAX`.
pub fn encode(patch: &Patch) -> Result<Vec<u8>, PatchError> {
    let total_len = encoded_len(patch)?;
    let mut out = Vec::with_capacity(total_len);

    out.extend_from_slice(&MAGIC_HEADER);
    encode_vlv(patch.source_size(), &mut out);
    encode_vlv(patch.target_size(), &mut out);

    for record in patch.records() {
        encode_vlv(record.skip(), &mut out);
        out.extend_from_slice(record.xor_bytes());
        out.push(0);
    }

    out.extend_from_slice(&patch.source_crc32().to_le_bytes());
    out.extend_from_slice(&patch.target_crc32().to_le_bytes());

    let patch_crc = crc32(&out);
    out.extend_from_slice(&patch_crc.to_le_bytes());

    Ok(out)
}

fn encoded_len(patch: &Patch) -> Result<usize, PatchError> {
    let max_len = isize_max_usize();
    let mut total = HEADER_LEN
        .checked_add(vlv_encoded_len(patch.source_size()))
        .and_then(|acc| acc.checked_add(vlv_encoded_len(patch.target_size())))
        .and_then(|acc| acc.checked_add(FOOTER_LEN))
        .ok_or(PatchError::CapacityExceeded)?;
    if total > max_len {
        return Err(PatchError::CapacityExceeded);
    }

    for record in patch.records() {
        total = total
            .checked_add(vlv_encoded_len(record.skip()))
            .and_then(|acc| acc.checked_add(record.xor_bytes().len()))
            .and_then(|acc| acc.checked_add(TERMINATOR_LEN))
            .ok_or(PatchError::CapacityExceeded)?;
        if total > max_len {
            return Err(PatchError::CapacityExceeded);
        }
    }

    Ok(total)
}

#[expect(
    clippy::as_conversions,
    reason = "isize::MAX is always non-negative and fits in usize"
)]
const fn isize_max_usize() -> usize {
    isize::MAX as usize
}

const fn map_vlv_error(err: VlvError, offset: usize) -> PatchError {
    match err {
        VlvError::Overflow => PatchError::VarintOverflow { offset },
        VlvError::UnexpectedEof => PatchError::UnexpectedEof { offset },
    }
}

const fn read_u32_le(raw: &[u8], offset: usize) -> u32 {
    #[expect(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "callers ensure offset + 4 <= raw.len()"
    )]
    u32::from_le_bytes([
        raw[offset],
        raw[offset + 1],
        raw[offset + 2],
        raw[offset + 3],
    ])
}

#[expect(
    clippy::as_conversions,
    reason = "usize widens losslessly to u128 on all Rust targets"
)]
const fn usize_to_u128(value: usize) -> u128 {
    value as u128
}
