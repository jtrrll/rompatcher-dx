use std::num::{NonZeroU16, NonZeroUsize};

use super::model::{Offset, Payload, Record};
use super::{
    EOF_MARKER, EOF_OFFSET, MAGIC_HEADER, Patch, PatchError, REGULAR_HEADER_LEN, RLE_RECORD_LEN,
};

const RLE_TAG: [u8; 2] = [0, 0];
const TRUNCATE_LEN: usize = 3;

/// Encodes a well-formed IPS patch to bytes.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the encoded byte length exceeds platform capacity.
pub fn encode(patch: &Patch) -> Result<Vec<u8>, PatchError> {
    let total_len = encoded_len(patch).ok_or(PatchError::CapacityExceeded)?;
    let mut output = Vec::new();
    if output.try_reserve_exact(total_len).is_err() {
        return Err(PatchError::CapacityExceeded);
    }

    output.extend_from_slice(&MAGIC_HEADER);
    patch
        .records()
        .iter()
        .for_each(|record| encode_record(record, &mut output));
    output.extend_from_slice(&EOF_MARKER);
    if let Some(truncate) = patch.truncate() {
        output.extend_from_slice(&encode_offset(truncate));
    }

    Ok(output)
}

/// Decodes an IPS patch from raw bytes.
///
/// # Errors
///
/// Returns a [`PatchError`] if `raw` is not a valid IPS patch.
pub fn decode(raw: &[u8]) -> Result<Patch, PatchError> {
    let mut rest = raw
        .strip_prefix(&MAGIC_HEADER)
        .ok_or(PatchError::InvalidHeader)?;
    let mut records = Vec::new();

    loop {
        let (offset, after_offset) = take_offset(rest, raw.len())?;
        if offset.get() == EOF_OFFSET {
            match after_offset.len() {
                0 => return Ok(Patch::new(records, None)),
                TRUNCATE_LEN => {
                    let (truncate, _) = take_offset(after_offset, raw.len())?;
                    return Ok(Patch::new(records, Some(truncate)));
                }
                _ => {}
            }
        }
        let (record, next) = decode_record(offset, after_offset, raw.len())?;
        if records.try_reserve(1).is_err() {
            return Err(PatchError::CapacityExceeded);
        }
        records.push(record);
        rest = next;
    }
}

const fn encode_offset(offset: Offset) -> [u8; 3] {
    let [_, high, mid, low] = offset.get().to_be_bytes();
    [high, mid, low]
}

fn encode_record(record: &Record, output: &mut Vec<u8>) {
    match record {
        Record::Regular { offset, payload } => {
            output.extend_from_slice(&encode_offset(*offset));
            output.extend_from_slice(&payload.len().get().to_be_bytes());
            output.extend_from_slice(payload.as_slice());
        }
        Record::RunLengthEncoded {
            offset,
            size,
            value,
        } => {
            output.extend_from_slice(&encode_offset(*offset));
            output.extend_from_slice(&RLE_TAG);
            output.extend_from_slice(&size.get().to_be_bytes());
            output.push(*value);
        }
    }
}

fn encoded_len(patch: &Patch) -> Option<usize> {
    let trailer_len = patch.truncate().map_or(0, |_| TRUNCATE_LEN);
    let framing_len = MAGIC_HEADER
        .len()
        .checked_add(EOF_MARKER.len())?
        .checked_add(trailer_len)?;

    patch
        .records()
        .iter()
        .try_fold(framing_len, |total, record| {
            let record_len = match record {
                Record::Regular { payload, .. } => {
                    REGULAR_HEADER_LEN.checked_add(NonZeroUsize::from(payload.len()).get())?
                }
                Record::RunLengthEncoded { .. } => RLE_RECORD_LEN,
            };
            total.checked_add(record_len)
        })
}

fn decode_record(
    offset: Offset,
    rest: &[u8],
    total_len: usize,
) -> Result<(Record, &[u8]), PatchError> {
    let (raw_size, after_size) = take_u16(rest, total_len)?;
    if let Some(size) = NonZeroU16::new(raw_size) {
        let (payload_bytes, tail) = take_bytes(after_size, NonZeroUsize::from(size), total_len)?;
        let owned = try_clone_slice(payload_bytes)?;
        #[expect(
            clippy::expect_used,
            reason = "slice length equals NonZeroU16, which is in 1..=MAX_RECORD_LEN"
        )]
        let payload = Payload::new(owned).expect("NonZeroU16 length fits in Payload");
        Ok((Record::Regular { offset, payload }, tail))
    } else {
        let (raw_rle_size, after_rle_size) = take_u16(after_size, total_len)?;
        let (value, tail) = take_u8(after_rle_size, total_len)?;
        let size = NonZeroU16::new(raw_rle_size).ok_or_else(|| PatchError::ZeroRunLength {
            offset: offset.get(),
        })?;
        Ok((
            Record::RunLengthEncoded {
                offset,
                size,
                value,
            },
            tail,
        ))
    }
}

const fn take_offset(rest: &[u8], total_len: usize) -> Result<(Offset, &[u8]), PatchError> {
    let Some((&[high, mid, low], tail)) = rest.split_first_chunk::<3>() else {
        return Err(PatchError::UnexpectedEof {
            offset: total_len.saturating_sub(rest.len()),
        });
    };
    let value = u32::from_be_bytes([0, high, mid, low]);
    #[expect(
        clippy::expect_used,
        reason = "24-bit unsigned value is always <= MAX_OFFSET"
    )]
    let offset = Offset::new(value).expect("24-bit value fits in Offset");
    Ok((offset, tail))
}

const fn take_u16(rest: &[u8], total_len: usize) -> Result<(u16, &[u8]), PatchError> {
    let Some((&bytes, tail)) = rest.split_first_chunk::<2>() else {
        return Err(PatchError::UnexpectedEof {
            offset: total_len.saturating_sub(rest.len()),
        });
    };
    Ok((u16::from_be_bytes(bytes), tail))
}

const fn take_u8(rest: &[u8], total_len: usize) -> Result<(u8, &[u8]), PatchError> {
    let Some((&byte, tail)) = rest.split_first() else {
        return Err(PatchError::UnexpectedEof {
            offset: total_len.saturating_sub(rest.len()),
        });
    };
    Ok((byte, tail))
}

const fn take_bytes(
    rest: &[u8],
    len: NonZeroUsize,
    total_len: usize,
) -> Result<(&[u8], &[u8]), PatchError> {
    let Some((head, tail)) = rest.split_at_checked(len.get()) else {
        return Err(PatchError::UnexpectedEof {
            offset: total_len.saturating_sub(rest.len()),
        });
    };
    Ok((head, tail))
}

fn try_clone_slice(bytes: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut owned = Vec::new();
    if owned.try_reserve_exact(bytes.len()).is_err() {
        return Err(PatchError::CapacityExceeded);
    }
    owned.extend_from_slice(bytes);
    Ok(owned)
}
