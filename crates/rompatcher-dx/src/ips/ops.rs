use std::iter;
use std::num::{NonZeroU16, NonZeroUsize};
use std::ops::Range;

use super::codec::encode;
use super::model::{Offset, Payload, Record};
use super::{
    EOF_OFFSET, MAX_END, MAX_OFFSET, MAX_RECORD_LEN, Patch, PatchError, REGULAR_HEADER_LEN,
    RLE_RECORD_LEN,
};

#[derive(Clone, Copy)]
enum RunPosition {
    Interior,
    Leading,
    Standalone,
    Trailing,
}

impl RunPosition {
    const fn rle_saves_bytes(self, run_len: usize) -> bool {
        match self {
            Self::Standalone => RLE_RECORD_LEN < REGULAR_HEADER_LEN.saturating_add(run_len),
            Self::Leading | Self::Trailing => RLE_RECORD_LEN < run_len,
            Self::Interior => RLE_RECORD_LEN.saturating_add(REGULAR_HEADER_LEN) < run_len,
        }
    }
}

/// Applies a well-formed IPS patch to `source`.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the target ROM length exceeds platform capacity.
pub fn apply(source: &[u8], patch: &Patch) -> Result<Vec<u8>, PatchError> {
    let final_len = target_len(source.len(), patch)?;
    let mut target = Vec::new();
    if target.try_reserve_exact(final_len).is_err() {
        return Err(PatchError::CapacityExceeded);
    }

    let copy_len = source.len().min(final_len);
    if let Some(prefix) = source.get(..copy_len) {
        target.extend_from_slice(prefix);
    }
    target.resize(final_len, 0);

    patch
        .records()
        .iter()
        .for_each(|record| apply_record(&mut target, record));

    Ok(target)
}

/// Creates an IPS patch transforming `source` into `target`.
///
/// # Errors
///
/// Returns [`PatchError::TargetTooLargeToShrink`] or [`PatchError::HighOffsetMismatch`]
/// if `(source, target)` cannot be represented as an IPS patch, or
/// [`PatchError::CapacityExceeded`] if the created patch exceeds platform capacity.
pub fn create(source: &[u8], target: &[u8]) -> Result<Vec<u8>, PatchError> {
    let truncate = if target.len() < source.len() {
        let Some(offset) = u32::try_from(target.len()).ok().and_then(Offset::new) else {
            return Err(PatchError::TargetTooLargeToShrink {
                target_len: target.len(),
            });
        };
        Some(offset)
    } else {
        None
    };

    if let Ok(max_end) = usize::try_from(MAX_END) {
        if let Some(high_target) = target.get(max_end..) {
            if let Some(offset) = high_target
                .iter()
                .enumerate()
                .map(|(rel, &target_byte)| (max_end.saturating_add(rel), target_byte))
                .find_map(|(offset, target_byte)| {
                    (source.get(offset) != Some(&target_byte)).then_some(offset)
                })
            {
                return Err(PatchError::HighOffsetMismatch { offset });
            }
        }
    }

    let scan_len = target
        .len()
        .min(usize::try_from(MAX_END).unwrap_or(usize::MAX));
    let mut records = Vec::new();
    diff_ranges(source, target, scan_len)
        .try_for_each(|range| emit_range(target, range, &mut records))?;

    encode(&Patch::new(records, truncate))
}

fn apply_record(target: &mut [u8], record: &Record) {
    let Ok(start) = usize::try_from(record.offset().get()) else {
        return;
    };
    let Some(tail) = target.get_mut(start..) else {
        return;
    };
    match record {
        Record::Regular { payload, .. } => {
            let bytes = payload.as_slice();
            let write_len = tail.len().min(bytes.len());
            if let (Some(dst), Some(src)) = (tail.get_mut(..write_len), bytes.get(..write_len)) {
                dst.copy_from_slice(src);
            }
        }
        Record::RunLengthEncoded { size, value, .. } => {
            let write_len = tail.len().min(NonZeroUsize::from(*size).get());
            if let Some(dst) = tail.get_mut(..write_len) {
                dst.fill(*value);
            }
        }
    }
}

fn target_len(source_len: usize, patch: &Patch) -> Result<usize, PatchError> {
    let raw_max_end = patch.records().iter().map(Record::end).max().unwrap_or(0);
    let Ok(max_end) = usize::try_from(raw_max_end) else {
        return Err(PatchError::CapacityExceeded);
    };
    let expanded_len = source_len.max(max_end);
    match patch.truncate() {
        Some(limit) => {
            let Ok(limit_len) = usize::try_from(limit.get()) else {
                return Err(PatchError::CapacityExceeded);
            };
            Ok(expanded_len.min(limit_len))
        }
        None => Ok(expanded_len),
    }
}

fn needs_write(source: &[u8], target: &[u8], index: usize) -> bool {
    let Some(&target_byte) = target.get(index) else {
        return false;
    };
    match source.get(index) {
        Some(&source_byte) => source_byte != target_byte,
        None => target_byte != 0 || index.checked_add(1) == Some(target.len()),
    }
}

fn diff_ranges<'rom>(
    source: &'rom [u8],
    target: &'rom [u8],
    scan_len: usize,
) -> impl Iterator<Item = Range<usize>> + 'rom {
    let mut cursor = 0_usize;
    iter::from_fn(move || {
        let start = (cursor..scan_len).find(|&idx| needs_write(source, target, idx))?;
        let end = iter::successors(Some(start), |&pos| {
            let limit = scan_len.min(pos.saturating_add(REGULAR_HEADER_LEN).saturating_add(1));
            (pos.saturating_add(1)..limit).find(|&idx| needs_write(source, target, idx))
        })
        .last()
        .map_or(start, |last| last.saturating_add(1));
        cursor = end;
        Some(start..end)
    })
}

fn emit_range(
    target: &[u8],
    range: Range<usize>,
    records: &mut Vec<Record>,
) -> Result<(), PatchError> {
    let trailing_start = byte_runs(target, range.clone()).try_fold(
        range.start,
        |pending_start, run| -> Result<usize, PatchError> {
            let Ok(start_u32) = u32::try_from(run.start) else {
                return Err(PatchError::CapacityExceeded);
            };
            let can_start_rle = start_u32 != EOF_OFFSET && start_u32 <= MAX_OFFSET;
            let can_end_rle = run.end == range.end
                || u32::try_from(run.end).is_ok_and(|value| value <= MAX_OFFSET);
            let position = match (pending_start < run.start, run.end < range.end) {
                (false, false) => RunPosition::Standalone,
                (false, true) => RunPosition::Leading,
                (true, false) => RunPosition::Trailing,
                (true, true) => RunPosition::Interior,
            };

            if can_start_rle && can_end_rle && position.rle_saves_bytes(run.len()) {
                if pending_start < run.start {
                    emit_regular_range(target, pending_start..run.start, records)?;
                }
                if let Some(record) = build_rle_record(target, start_u32, &run) {
                    push_record(records, record)?;
                    return Ok(run.end);
                }
            }

            Ok(pending_start)
        },
    )?;

    if trailing_start < range.end {
        emit_regular_range(target, trailing_start..range.end, records)?;
    }

    Ok(())
}

fn byte_runs(target: &[u8], range: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
    let max_record_len = usize::from(MAX_RECORD_LEN);
    let mut pos = range.start;
    iter::from_fn(move || {
        if pos >= range.end {
            return None;
        }
        let run_end = match u32::try_from(pos) {
            Ok(EOF_OFFSET) => pos.saturating_add(1),
            Ok(value) if value <= MAX_OFFSET => {
                let run_limit = range.end.min(pos.saturating_add(max_record_len));
                same_byte_run_end(target, pos, run_limit)
            }
            _ => range.end,
        };
        let run = pos..run_end;
        pos = run_end;
        Some(run)
    })
}

fn emit_regular_range(
    target: &[u8],
    range: Range<usize>,
    records: &mut Vec<Record>,
) -> Result<(), PatchError> {
    regular_chunks(range).try_for_each(|chunk| {
        let (offset, slice_range) = chunk?;
        let record = build_record(target, offset, slice_range)?;
        push_record(records, record)
    })
}

fn regular_chunks(
    range: Range<usize>,
) -> impl Iterator<Item = Result<(Offset, Range<usize>), PatchError>> {
    let max_record_len = usize::from(MAX_RECORD_LEN);
    let mut pos = range.start;
    iter::from_fn(move || {
        if pos >= range.end {
            return None;
        }
        let current = pos;
        let Ok(pos_u32) = u32::try_from(current) else {
            pos = range.end;
            return Some(Err(PatchError::CapacityExceeded));
        };
        let clamped = pos_u32.min(MAX_OFFSET);
        let start_u32 = if clamped == EOF_OFFSET {
            clamped.saturating_sub(1)
        } else {
            clamped
        };
        #[expect(
            clippy::expect_used,
            reason = "clamped <= MAX_OFFSET and start_u32 <= clamped"
        )]
        let offset = Offset::new(start_u32).expect("clamped start fits in Offset");
        let Ok(record_start) = usize::try_from(start_u32) else {
            pos = range.end;
            return Some(Err(PatchError::CapacityExceeded));
        };
        let record_end = range.end.min(record_start.saturating_add(max_record_len));
        pos = record_end;
        Some(Ok((offset, record_start..record_end)))
    })
}

fn same_byte_run_end(target: &[u8], start: usize, limit: usize) -> usize {
    let Some(slice) = target.get(start..limit) else {
        return start;
    };
    let Some((&first, rest)) = slice.split_first() else {
        return start;
    };
    let extra = rest.iter().take_while(|&&byte| byte == first).count();
    start.saturating_add(1).saturating_add(extra)
}

fn build_rle_record(target: &[u8], offset_u32: u32, run: &Range<usize>) -> Option<Record> {
    let offset = Offset::new(offset_u32)?;
    let len = u16::try_from(run.len()).ok()?;
    let size = NonZeroU16::new(len)?;
    let &value = target.get(run.start)?;
    Some(Record::RunLengthEncoded {
        offset,
        size,
        value,
    })
}

fn build_record(target: &[u8], offset: Offset, range: Range<usize>) -> Result<Record, PatchError> {
    #[expect(
        clippy::expect_used,
        reason = "regular_chunks ensures start < end <= target.len()"
    )]
    let slice = target.get(range).expect("record range within target");
    if let Some((size, value)) = uniform_rle(slice) {
        return Ok(Record::RunLengthEncoded {
            offset,
            size,
            value,
        });
    }

    let mut owned = Vec::new();
    if owned.try_reserve_exact(slice.len()).is_err() {
        return Err(PatchError::CapacityExceeded);
    }
    owned.extend_from_slice(slice);
    #[expect(
        clippy::expect_used,
        reason = "regular_chunks ensures 1 <= slice.len() <= MAX_RECORD_LEN"
    )]
    let payload = Payload::new(owned).expect("record slice fits in Payload");
    Ok(Record::Regular { offset, payload })
}

fn uniform_rle(slice: &[u8]) -> Option<(NonZeroU16, u8)> {
    if !RunPosition::Standalone.rle_saves_bytes(slice.len()) {
        return None;
    }
    let (&first, rest) = slice.split_first()?;
    if !rest.iter().all(|&byte| byte == first) {
        return None;
    }
    let len = u16::try_from(slice.len()).ok()?;
    let size = NonZeroU16::new(len)?;
    Some((size, first))
}

fn push_record(records: &mut Vec<Record>, record: Record) -> Result<(), PatchError> {
    if records.try_reserve(1).is_err() {
        return Err(PatchError::CapacityExceeded);
    }
    records.push(record);
    Ok(())
}
