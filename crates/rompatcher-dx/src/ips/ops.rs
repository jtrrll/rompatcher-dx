use std::num::NonZeroU16;

#[cfg(verus_only)]
use vstd::math::{max, min};
use vstd::prelude::*;
use vstd::slice::slice_to_vec;

use super::codec::encode;
#[cfg(verus_only)]
use super::model::spec_records;
use super::model::{Offset, Payload, Record};
#[cfg(verus_only)]
use super::spec::{
    SpecPatch, SpecRecord, spec_apply, spec_apply_record, spec_apply_records, spec_encode,
    spec_encode_record, spec_encode_records,
};
use super::{
    EOF_OFFSET, MAX_END, MAX_OFFSET, MAX_RECORD_LEN, Patch, PatchError, REGULAR_HEADER_LEN,
    RLE_RECORD_LEN,
};

verus! {

#[derive(Clone, Copy)]
enum RunPosition {
    Interior,
    Leading,
    Standalone,
    Trailing,
}

impl RunPosition {
    const fn rle_saves_bytes(self, run_len: usize) -> (saves: bool)
        ensures
            saves ==> run_len >= 4,
            matches!(self, Self::Standalone) && saves ==> RLE_RECORD_LEN < REGULAR_HEADER_LEN
                + run_len,
    {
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
pub fn apply(source: &[u8], patch: &Patch) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(target) => target@ =~= spec_apply(source@, patch@),
            Err(_) => spec_apply(source@, patch@).len() > isize::MAX,
        },
{
    proof {
        patch.lemma_well_formed();
        lemma_apply_len(source@, patch@);
    }
    let final_len = target_len(source.len(), patch)?;
    let mut target: Vec<u8> = Vec::with_capacity(final_len);

    let copy_len = source.len().min(final_len);
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves copy_len <= source.len()"
    )]
    target.extend_from_slice(&source[..copy_len]);
    let ghost copied = target@;
    target.resize(final_len, 0);

    proof {
        assert(patch@.records.take(0) =~= Seq::empty());
        assert forall|i: int| 0 <= i < final_len implies (#[trigger] target@[i]) == if i
            < source@.len()
        {
            source@[i]
        } else {
            0u8
        } by {
            if i < copy_len {
                assert(target@[i] == copied[i]);
            }
        };
    }

    let records = patch.records();
    for record in it: records
        invariant
            spec_records(records@) == patch@.records,
            target@.len() == final_len,
            forall|i: int|
                0 <= i < final_len ==> {
                    let applied = spec_apply_records(source@, patch@.records.take(it.index()));
                    #[trigger] target@[i] == if i < applied.len() {
                        applied[i]
                    } else {
                        0u8
                    }
                },
    {
        broadcast use lemma_apply_records_take_step;

        apply_record(target.as_mut_slice(), record);
    }

    proof {
        assert(patch@.records.take(records.len() as int) =~= patch@.records);
        lemma_apply_records_len(source@, patch@.records);
    }
    Ok(target)
}

/// Creates an IPS patch transforming `source` into `target`.
///
/// # Errors
///
/// Returns [`PatchError::TargetTooLargeToShrink`] or [`PatchError::HighOffsetMismatch`]
/// if `(source, target)` cannot be represented as an IPS patch, or
/// [`PatchError::CapacityExceeded`] if the created patch exceeds platform capacity.
pub fn create(source: &[u8], target: &[u8]) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(raw) => {
                &&& spec_expressible(source@, target@)
                &&& exists|patch: SpecPatch| {
                    &&& #[trigger] patch.well_formed()
                    &&& spec_encode(patch) =~= raw@
                    &&& spec_apply(source@, patch) =~= target@
                    &&& patch.records.all(|r: SpecRecord| r.offset() != EOF_OFFSET as nat)
                }
            }
            Err(_) => !spec_expressible(source@, target@),
        },
{
    let (truncate, max_end_usize) = check_expressible(source, target)?;
    let scan_len = target.len().min(max_end_usize);
    let mut records: Vec<Record> = Vec::new();
    let mut cursor: usize = 0;

    while cursor < scan_len
        invariant
            scan_len == min(target@.len() as int, MAX_END as int),
            cursor <= scan_len,
            spec_records(records@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
            forall|i: int|
                0 <= i < cursor ==> #[trigger] spec_covered(spec_records(records@), i)
                    || !spec_needs_write(source@, target@, i),
            cursor > MAX_OFFSET ==> forall|i: int|
                cursor <= i < min(scan_len as int, cursor + REGULAR_HEADER_LEN) ==> !spec_needs_write(
                    source@,
                    target@,
                    i,
                ),
            spec_encode_records(spec_records(records@)).len() <= spec_size_budget(cursor as int),
        decreases scan_len - cursor,
    {
        if let Some(start) = find_next_diff(source, target, cursor, scan_len) {
            let end = extend_diff_range(source, target, start, scan_len);
            emit_range(target, start, end, &mut records);
            cursor = end;
        } else {
            cursor = scan_len;
        }
    }

    let patch = Patch::new(records, truncate);
    proof {
        lemma_matching_records_apply(source@, target@, patch@);
        assert(spec_encode(patch@).len() <= isize::MAX);
    }

    let raw = encode(&patch)?;
    proof {
        assert(patch@.well_formed());
        assert(patch@.records.all(|r: SpecRecord| r.offset() != EOF_OFFSET as nat));
    }
    Ok(raw)
}

fn check_expressible(source: &[u8], target: &[u8]) -> (result: Result<
    (Option<Offset>, usize),
    PatchError,
>)
    ensures
        match result {
            Ok((truncate, max_end_usize)) => {
                &&& spec_expressible(source@, target@)
                &&& max_end_usize == MAX_END
                &&& match truncate {
                    Some(offset) => target@.len() < source@.len() && offset.get() as nat
                        == target@.len(),
                    None => target@.len() >= source@.len(),
                }
            }
            Err(_) => !spec_expressible(source@, target@),
        },
{
    let truncate = if target.len() < source.len() {
        let Ok(len_u32) = u32::try_from(target.len()) else {
            return Err(PatchError::TargetTooLargeToShrink {
                target_len: target.len(),
            });
        };
        let Some(offset) = Offset::new(len_u32) else {
            return Err(PatchError::TargetTooLargeToShrink {
                target_len: target.len(),
            });
        };
        Some(offset)
    } else {
        None
    };

    let Ok(max_end_usize) = usize::try_from(MAX_END) else {
        return Err(PatchError::CapacityExceeded);
    };
    let mut check_idx = max_end_usize;
    while check_idx < target.len()
        invariant
            max_end_usize == MAX_END,
            MAX_END <= check_idx,
            check_idx > MAX_END ==> check_idx <= source@.len(),
            forall|i: int|
                MAX_END <= i < check_idx && i < target@.len() ==> i < source@.len()
                    && source@[i] == (#[trigger] target@[i]),
        decreases target@.len() - check_idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves check_idx < target.len() and check_idx < source.len() when indexed"
        )]
        if check_idx >= source.len() || source[check_idx] != target[check_idx] {
            proof {
                if spec_expressible(source@, target@) {
                    let b = target@[check_idx as int];
                    assert(check_idx < source@.len() && source@[check_idx as int] == b);
                }
            }
            return Err(PatchError::HighOffsetMismatch { offset: check_idx });
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves check_idx < target.len() <= usize::MAX"
        )]
        {
            check_idx += 1;
        }
    }

    Ok((truncate, max_end_usize))
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "Verus proves start + write_len <= target.len() and write_len <= record.len()"
)]
fn apply_record(target: &mut [u8], record: &Record)
    ensures
        final(target)@.len() == old(target)@.len(),
        forall|i: int|
            0 <= i < final(target)@.len() ==> (#[trigger] final(target)@[i]) == if record.spec_view()
                .offset() <= i < record.spec_view().end()
            {
                spec_record_byte(record.spec_view(), i)
            } else {
                old(target)@[i]
            },
{
    let start = usize::try_from(record.offset().get()).unwrap();
    if start >= target.len() {
        return;
    }
    let avail = target.len() - start;
    match record {
        Record::Regular { payload, .. } => {
            let bytes = payload.as_slice();
            let write_len = avail.min(bytes.len());
            target[start..start + write_len].copy_from_slice(&bytes[..write_len]);
        }
        Record::RunLengthEncoded { size, value, .. } => {
            let write_len = avail.min(usize::from(size.get()));
            let mut offset = 0_usize;
            while offset < write_len
                invariant
                    start + write_len <= target.len(),
                    offset <= write_len,
                    target@.len() == old(target)@.len(),
                    forall|i: int|
                        0 <= i < target@.len() ==> (#[trigger] target@[i]) == if start <= i < start
                            + offset
                        {
                            *value
                        } else {
                            old(target)@[i]
                        },
                decreases write_len - offset,
            {
                target[start + offset] = *value;
                offset += 1;
            }
        }
    }
}

fn target_len(source_len: usize, patch: &Patch) -> (result: Result<usize, PatchError>)
    ensures
        ({
            let expected = match patch@.truncate {
                Some(limit) => min(
                    max(source_len as int, spec_max_end(patch@.records) as int),
                    limit as int,
                ) as nat,
                None => max(source_len as int, spec_max_end(patch@.records) as int) as nat,
            };
            match result {
                Ok(len) => len as nat == expected && len <= isize::MAX,
                Err(_) => expected > isize::MAX,
            }
        }),
{
    let records = patch.records();
    let mut raw_max_end: u32 = 0;

    for record in it: records
        invariant
            spec_records(records@) == patch@.records,
            raw_max_end as nat == spec_max_end(patch@.records.take(it.index())),
    {
        broadcast use lemma_max_end_take_step;

        let end = record.end();
        if end > raw_max_end {
            raw_max_end = end;
        }
    }

    proof {
        assert(patch@.records.take(records.len() as int) =~= patch@.records);
    }

    let Ok(max_end) = usize::try_from(raw_max_end) else {
        return Err(PatchError::CapacityExceeded);
    };
    let expanded_len = source_len.max(max_end);
    let final_len = match patch.truncate() {
        Some(limit) => {
            let Ok(limit_len) = usize::try_from(limit.get()) else {
                return Err(PatchError::CapacityExceeded);
            };
            expanded_len.min(limit_len)
        }
        None => expanded_len,
    };
    if isize::try_from(final_len).is_err() {
        return Err(PatchError::CapacityExceeded);
    }
    Ok(final_len)
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves index < target.len() and index < source.len() when indexed"
)]
const fn needs_write(source: &[u8], target: &[u8], index: usize) -> (needed: bool)
    requires
        index < target@.len(),
    ensures
        needed == spec_needs_write(source@, target@, index as int),
{
    if index < source.len() {
        source[index] != target[index]
    } else {
        target[index] != 0 || index + 1 == target.len()
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    reason = "Verus proves idx < scan_len <= usize::MAX"
)]
const fn find_next_diff(source: &[u8], target: &[u8], cursor: usize, scan_len: usize) -> (found: Option<
    usize,
>)
    requires
        cursor <= scan_len <= target@.len(),
    ensures
        match found {
            Some(start) => {
                &&& cursor <= start < scan_len
                &&& spec_needs_write(source@, target@, start as int)
                &&& forall|i: int| cursor <= i < start ==> !spec_needs_write(source@, target@, i)
            }
            None => forall|i: int| cursor <= i < scan_len ==> !spec_needs_write(source@, target@, i),
        },
{
    let mut idx = cursor;
    while idx < scan_len
        invariant
            cursor <= idx <= scan_len <= target@.len(),
            forall|i: int| cursor <= i < idx ==> !spec_needs_write(source@, target@, i),
        decreases scan_len - idx,
    {
        if needs_write(source, target, idx) {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

#[expect(
    clippy::arithmetic_side_effects,
    reason = "Verus proves start < probe <= scan_len <= usize::MAX and last_diff < probe"
)]
const fn extend_diff_range(source: &[u8], target: &[u8], start: usize, scan_len: usize) -> (end: usize)
    requires
        start < scan_len <= target@.len(),
        spec_needs_write(source@, target@, start as int),
    ensures
        start < end <= scan_len,
        forall|i: int|
            end <= i < min(scan_len as int, end + REGULAR_HEADER_LEN) ==> !spec_needs_write(
                source@,
                target@,
                i,
            ),
{
    let mut last_diff = start;
    let mut probe = start + 1;
    while probe < scan_len && probe - last_diff <= REGULAR_HEADER_LEN
        invariant
            start <= last_diff < probe <= scan_len <= target@.len(),
            forall|i: int| last_diff < i < probe ==> !spec_needs_write(source@, target@, i),
        decreases scan_len - probe,
    {
        if needs_write(source, target, probe) {
            last_diff = probe;
        }
        probe += 1;
    }
    last_diff + 1
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::unwrap_used,
    reason = "Verus proves run bounds fit in u32 and <= MAX_END"
)]
fn emit_range(target: &[u8], start: usize, end: usize, records: &mut Vec<Record>)
    requires
        start < end <= target@.len(),
        end <= MAX_END,
        spec_records(old(records)@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
    ensures
        spec_records(final(records)@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
        forall|i: int|
            spec_covered(spec_records(old(records)@), i) || (start <= i < end)
                ==> #[trigger] spec_covered(spec_records(final(records)@), i),
        spec_encode_records(spec_records(final(records)@)).len() <= spec_encode_records(
            spec_records(old(records)@),
        ).len() + if start <= MAX_OFFSET {
            spec_size_budget(end as int) - spec_size_budget(start as int)
        } else {
            REGULAR_HEADER_LEN + MAX_RECORD_LEN
        },
{
    let ghost init_recs = spec_records(records@);
    let ghost init_bytes = spec_encode_records(init_recs).len();

    if start > usize::try_from(MAX_OFFSET).unwrap() {
        emit_regular_range(target, start, end, records);
        return;
    }

    let max_offset = usize::try_from(MAX_OFFSET).unwrap();
    let eof_offset = usize::try_from(EOF_OFFSET).unwrap();
    let max_record_len = usize::from(MAX_RECORD_LEN);

    let mut pending_start = start;
    let mut pos = start;

    while pos < end
        invariant
            start <= pending_start <= pos <= end <= target@.len(),
            end <= MAX_END,
            start <= MAX_OFFSET,
            pending_start == end || pending_start <= MAX_OFFSET,
            max_offset == MAX_OFFSET,
            eof_offset == EOF_OFFSET,
            max_record_len == MAX_RECORD_LEN,
            spec_records(records@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
            forall|i: int|
                spec_covered(init_recs, i) || (start <= i < pending_start)
                    ==> #[trigger] spec_covered(spec_records(records@), i),
            spec_encode_records(spec_records(records@)).len() <= init_bytes + spec_size_budget(
                pending_start as int,
            ) - spec_size_budget(start as int),
        decreases end - pos,
    {
        let run_start = pos;
        let run_end = if pos == eof_offset {
            pos + 1
        } else if pos <= max_offset {
            let run_limit = end.min(pos + max_record_len);
            same_byte_run_end(target, pos, run_limit)
        } else {
            end
        };
        pos = run_end;

        let can_start_rle = run_start != eof_offset && run_start <= max_offset;
        let can_end_rle = run_end == end || run_end <= max_offset;
        let position = match (pending_start < run_start, run_end < end) {
            (false, false) => RunPosition::Standalone,
            (false, true) => RunPosition::Leading,
            (true, false) => RunPosition::Trailing,
            (true, true) => RunPosition::Interior,
        };

        if can_start_rle && can_end_rle && position.rle_saves_bytes(run_end - run_start) {
            if pending_start < run_start {
                emit_regular_range(target, pending_start, run_start, records);
            }
            let record = build_rle_record(target, run_start, run_end);
            proof {
                lemma_push_record(records@, record, target@);
            }
            records.push(record);
            pending_start = run_end;
        }
    }

    if pending_start < end {
        emit_regular_range(target, pending_start, end, records);
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves start < end <= limit <= target.len()"
)]
const fn same_byte_run_end(target: &[u8], start: usize, limit: usize) -> (run_end: usize)
    requires
        start < limit <= target@.len(),
    ensures
        start < run_end <= limit,
        forall|i: int| start <= i < run_end ==> target@[i] == target@[start as int],
{
    let first = target[start];
    let mut end = start + 1;
    while end < limit && target[end] == first
        invariant
            start < end <= limit <= target@.len(),
            forall|i: int| start <= i < end ==> target@[i] == first,
        decreases limit - end,
    {
        end += 1;
    }
    end
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::unwrap_used,
    reason = "Verus proves record_start <= MAX_OFFSET and record_start < record_end <= MAX_END"
)]
fn emit_regular_range(target: &[u8], start: usize, end: usize, records: &mut Vec<Record>)
    requires
        start < end <= target@.len(),
        end <= MAX_END,
        spec_records(old(records)@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
    ensures
        spec_records(final(records)@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
        forall|i: int|
            spec_covered(spec_records(old(records)@), i) || (start <= i < end)
                ==> #[trigger] spec_covered(spec_records(final(records)@), i),
        spec_encode_records(spec_records(final(records)@)).len() <= spec_encode_records(
            spec_records(old(records)@),
        ).len() + if start <= MAX_OFFSET {
            spec_size_budget(end as int) - spec_size_budget(start as int)
        } else {
            REGULAR_HEADER_LEN + MAX_RECORD_LEN
        },
{
    let ghost init_recs = spec_records(records@);
    let ghost init_bytes = spec_encode_records(init_recs).len();
    let max_record_len = usize::from(MAX_RECORD_LEN);
    let mut pos = start;

    while pos < end
        invariant
            start <= pos <= end <= target@.len(),
            end <= MAX_END,
            max_record_len == MAX_RECORD_LEN,
            spec_records(records@).all(|r: SpecRecord| spec_record_matches_target(r, target@)),
            forall|i: int|
                spec_covered(init_recs, i) || (start <= i < pos) ==> #[trigger] spec_covered(
                    spec_records(records@),
                    i,
                ),
            start <= MAX_OFFSET && pos <= MAX_OFFSET ==> spec_encode_records(
                spec_records(records@),
            ).len() <= init_bytes + 9 * (pos - start),
            start <= MAX_OFFSET && pos > MAX_OFFSET && pos < end ==> spec_encode_records(
                spec_records(records@),
            ).len() <= init_bytes + 9 * (MAX_OFFSET - start) + REGULAR_HEADER_LEN + MAX_RECORD_LEN,
            start <= MAX_OFFSET && pos > MAX_OFFSET && pos == end ==> spec_encode_records(
                spec_records(records@),
            ).len() <= init_bytes + 9 * (MAX_OFFSET - start) + 2 * (REGULAR_HEADER_LEN
                + MAX_RECORD_LEN),
            start > MAX_OFFSET ==> (pos == start && spec_encode_records(spec_records(records@)).len()
                == init_bytes) || (pos == end && spec_encode_records(spec_records(records@)).len()
                <= init_bytes + REGULAR_HEADER_LEN + MAX_RECORD_LEN),
        decreases end - pos,
    {
        let pos_u32 = u32::try_from(pos).unwrap();
        let clamped = pos_u32.min(MAX_OFFSET);
        let start_u32 = if clamped == EOF_OFFSET {
            clamped - 1
        } else {
            clamped
        };
        let offset = Offset::new(start_u32).unwrap();
        let record_start = usize::try_from(start_u32).unwrap();
        let record_end = end.min(record_start + max_record_len);
        let record = build_record(target, offset, record_start, record_end);
        proof {
            lemma_push_record(records@, record, target@);
        }
        records.push(record);
        pos = record_end;
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "Verus proves start <= MAX_OFFSET, start != EOF_OFFSET, and 1 <= end - start <= MAX_RECORD_LEN"
)]
fn build_rle_record(target: &[u8], start: usize, end: usize) -> (record: Record)
    requires
        start < end <= target@.len(),
        start <= MAX_OFFSET,
        start != EOF_OFFSET,
        end - start <= MAX_RECORD_LEN,
        forall|i: int| start <= i < end ==> target@[i] == target@[start as int],
    ensures
        spec_record_matches_target(record.spec_view(), target@),
        record.spec_view().offset() == start,
        record.spec_view().end() == end,
        spec_encode_record(record.spec_view()).len() == RLE_RECORD_LEN,
{
    let offset = Offset::new(u32::try_from(start).unwrap()).unwrap();
    let len = u16::try_from(end - start).unwrap();
    let size = NonZeroU16::new(len).unwrap();
    let value = target[start];
    Record::RunLengthEncoded {
        offset,
        size,
        value,
    }
}

#[expect(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "Verus proves 1 <= end - start <= MAX_RECORD_LEN and start < end <= target.len()"
)]
fn build_record(target: &[u8], offset: Offset, start: usize, end: usize) -> (record: Record)
    requires
        offset.get() as int == start,
        start <= MAX_OFFSET,
        offset.get() != EOF_OFFSET,
        start < end <= target@.len(),
        end - start <= MAX_RECORD_LEN,
    ensures
        spec_record_matches_target(record.spec_view(), target@),
        record.spec_view().offset() == start,
        record.spec_view().end() == end,
        spec_encode_record(record.spec_view()).len() <= REGULAR_HEADER_LEN + (end - start),
{
    let slice = &target[start..end];
    if let Some((size, value)) = uniform_rle(slice) {
        proof {
            assert forall|i: int| start <= i < end implies value == target@[i] by {
                assert(slice@[i - start] == target@[i]);
            };
        }
        return Record::RunLengthEncoded {
            offset,
            size,
            value,
        };
    }

    let owned = slice_to_vec(slice);
    let payload = Payload::new(owned).unwrap();
    Record::Regular { offset, payload }
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves 1 <= idx <= slice.len()"
)]
fn uniform_rle(slice: &[u8]) -> (result: Option<(NonZeroU16, u8)>)
    requires
        1 <= slice@.len() <= MAX_RECORD_LEN,
    ensures
        match result {
            Some((size, value)) => {
                &&& size@ as int == slice@.len()
                &&& RLE_RECORD_LEN < REGULAR_HEADER_LEN + slice@.len()
                &&& forall|i: int| 0 <= i < slice@.len() ==> slice@[i] == value
            }
            None => true,
        },
{
    if !RunPosition::Standalone.rle_saves_bytes(slice.len()) {
        return None;
    }
    let first = slice[0];
    let mut idx = 1_usize;
    while idx < slice.len()
        invariant
            1 <= idx <= slice@.len(),
            forall|i: int| 0 <= i < idx ==> slice@[i] == first,
        decreases slice@.len() - idx,
    {
        if slice[idx] != first {
            return None;
        }
        idx += 1;
    }
    let len = u16::try_from(slice.len()).ok()?;
    let size = NonZeroU16::new(len)?;
    Some((size, first))
}

spec fn spec_max_end(records: Seq<SpecRecord>) -> nat {
    records.fold_left(
        0nat,
        |acc: nat, record: SpecRecord| max(acc as int, record.end() as int) as nat,
    )
}

/// Whether `(source, target)` can be represented by a well-formed IPS patch.
pub open spec fn spec_expressible(source: Seq<u8>, target: Seq<u8>) -> bool {
    &&& (target.len() < source.len() ==> target.len() <= MAX_OFFSET)
    &&& (forall|i: int|
        MAX_END <= i < target.len() ==> i < source.len() && source[i] == (#[trigger] target[i]))
}

spec fn spec_record_byte(record: SpecRecord, i: int) -> u8 {
    match record {
        SpecRecord::Regular { offset, payload } => payload[i - offset],
        SpecRecord::RunLengthEncoded { value, .. } => value,
    }
}

spec fn spec_record_matches_target(record: SpecRecord, target: Seq<u8>) -> bool {
    &&& record.well_formed()
    &&& record.offset() != EOF_OFFSET as nat
    &&& record.end() <= target.len()
    &&& forall|i: int|
        record.offset() <= i < record.end() ==> spec_record_byte(record, i) == target[i]
}

spec fn spec_needs_write(source: Seq<u8>, target: Seq<u8>, i: int) -> bool {
    0 <= i < target.len() && if i < source.len() {
        source[i] != target[i]
    } else {
        target[i] != 0u8 || i + 1 == target.len()
    }
}

spec fn spec_covered(records: Seq<SpecRecord>, i: int) -> bool {
    exists|k: int| 0 <= k < records.len() && (#[trigger] records[k]).offset() <= i < records[k].end()
}

spec fn spec_size_budget(cursor: int) -> int {
    if cursor <= MAX_OFFSET {
        9 * cursor
    } else {
        9 * MAX_OFFSET + 2 * (REGULAR_HEADER_LEN + MAX_RECORD_LEN) + 11_000 * (cursor - MAX_OFFSET)
    }
}

broadcast proof fn lemma_apply_records_take_step(
    source: Seq<u8>,
    records: Seq<SpecRecord>,
    n: int,
)
    requires
        0 <= n < records.len(),
    ensures
        #[trigger] spec_apply_records(source, records.take(n + 1)) == spec_apply_record(
            spec_apply_records(source, records.take(n)),
            records[n],
        ),
{
    let prefix = records.take(n + 1);
    assert(prefix.drop_last() =~= records.take(n));
    assert(prefix.last() == records[n]);
}

broadcast proof fn lemma_max_end_take_step(records: Seq<SpecRecord>, n: int)
    requires
        0 <= n < records.len(),
    ensures
        #[trigger] spec_max_end(records.take(n + 1)) == max(
            spec_max_end(records.take(n)) as int,
            records[n].end() as int,
        ) as nat,
{
    let prefix = records.take(n + 1);
    assert(prefix.drop_last() =~= records.take(n));
    assert(prefix.last() == records[n]);
}

proof fn lemma_apply_records_len(source: Seq<u8>, records: Seq<SpecRecord>)
    ensures
        spec_apply_records(source, records).len() == max(
            source.len() as int,
            spec_max_end(records) as int,
        ),
    decreases records.len(),
{
    if records.len() > 0 {
        lemma_apply_records_len(source, records.drop_last());
    }
}

proof fn lemma_apply_len(source: Seq<u8>, patch: SpecPatch)
    requires
        patch.well_formed(),
    ensures
        spec_apply(source, patch).len() == match patch.truncate {
            Some(limit) => min(
                max(source.len() as int, spec_max_end(patch.records) as int),
                limit as int,
            ),
            None => max(source.len() as int, spec_max_end(patch.records) as int),
        },
{
    lemma_apply_records_len(source, patch.records);
}

proof fn lemma_push_record(records: Seq<Record>, record: Record, target: Seq<u8>)
    requires
        spec_record_matches_target(record.spec_view(), target),
        spec_records(records).all(|r: SpecRecord| spec_record_matches_target(r, target)),
    ensures
        spec_records(records.push(record)) =~= spec_records(records).push(record.spec_view()),
        spec_records(records.push(record)).all(
            |r: SpecRecord| spec_record_matches_target(r, target),
        ),
        forall|i: int|
            spec_covered(spec_records(records), i) || (record.spec_view().offset() <= i
                < record.spec_view().end()) ==> #[trigger] spec_covered(
                spec_records(records.push(record)),
                i,
            ),
        spec_encode_records(spec_records(records.push(record))).len() == spec_encode_records(
            spec_records(records),
        ).len() + spec_encode_record(record.spec_view()).len(),
{
    let before = spec_records(records);
    let after = before.push(record.spec_view());
    assert(spec_records(records.push(record)) =~= after);
    assert(after.drop_last() =~= before);
    assert(after.last() == record.spec_view());
    assert forall|i: int|
        spec_covered(before, i) || (record.spec_view().offset() <= i < record.spec_view().end())
        implies #[trigger] spec_covered(after, i) by {
        if spec_covered(before, i) {
            let k = choose|k: int|
                0 <= k < before.len() && (#[trigger] before[k]).offset() <= i < before[k].end();
            assert(after[k] == before[k]);
        } else {
            assert(after[before.len() as int] == record.spec_view());
        }
    };
}

proof fn lemma_apply_records_high_offset_preserved(source: Seq<u8>, records: Seq<SpecRecord>)
    requires
        records.all(|r: SpecRecord| r.well_formed()),
    ensures
        max(source.len() as int, MAX_END as int) == max(
            spec_apply_records(source, records).len() as int,
            MAX_END as int,
        ),
        forall|i: int|
            MAX_END <= i < source.len() ==> (#[trigger] spec_apply_records(source, records)[i])
                == source[i],
    decreases records.len(),
{
    if records.len() > 0 {
        let init = records.drop_last();
        assert(init.all(|r: SpecRecord| r.well_formed())) by {
            assert forall|i: int| 0 <= i < init.len() implies (#[trigger] init[i]).well_formed() by {
                assert(init[i] == records[i]);
            };
        };
        lemma_apply_records_high_offset_preserved(source, init);
        let last = records.last();
        assert(last == records[records.len() - 1]);
        assert(last.well_formed());
        assert(last.end() <= MAX_END);
    }
}

proof fn lemma_apply_high_offset_preserved(source: Seq<u8>, patch: SpecPatch)
    requires
        patch.well_formed(),
        patch.truncate.is_none(),
    ensures
        max(source.len() as int, MAX_END as int) == max(
            spec_apply(source, patch).len() as int,
            MAX_END as int,
        ),
        forall|i: int|
            MAX_END <= i < source.len() ==> (#[trigger] spec_apply(source, patch)[i]) == source[i],
{
    lemma_apply_records_high_offset_preserved(source, patch.records);
}

proof fn lemma_matching_records_pointwise(
    source: Seq<u8>,
    target: Seq<u8>,
    records: Seq<SpecRecord>,
)
    requires
        records.all(|r: SpecRecord| spec_record_matches_target(r, target)),
    ensures
        spec_max_end(records) <= target.len(),
        forall|i: int|
            0 <= i < spec_apply_records(source, records).len() ==> (#[trigger] spec_apply_records(
                source,
                records,
            )[i]) == if spec_covered(records, i) {
                target[i]
            } else if i < source.len() {
                source[i]
            } else {
                0u8
            },
        forall|k: int| 0 <= k < records.len() ==> (#[trigger] records[k]).end() <= spec_max_end(records),
    decreases records.len(),
{
    if records.len() > 0 {
        let init = records.drop_last();
        let last = records.last();
        assert(init.all(|r: SpecRecord| spec_record_matches_target(r, target))) by {
            assert forall|i: int| 0 <= i < init.len() implies spec_record_matches_target(
                #[trigger] init[i],
                target,
            ) by {
                assert(init[i] == records[i]);
            };
        };
        assert(last == records[records.len() - 1]);
        assert(spec_record_matches_target(last, target));
        lemma_matching_records_pointwise(source, target, init);
        lemma_apply_records_len(source, init);

        let prev = spec_apply_records(source, init);
        let next = spec_apply_records(source, records);
        assert forall|i: int| 0 <= i < next.len() implies (#[trigger] next[i]) == if spec_covered(
            records,
            i,
        ) {
            target[i]
        } else if i < source.len() {
            source[i]
        } else {
            0u8
        } by {
            if last.offset() <= i < last.end() {
                assert(records[records.len() - 1] == last);
                assert(spec_covered(records, i));
                assert(next[i] == spec_record_byte(last, i));
            } else {
                if spec_covered(records, i) {
                    let k = choose|k: int|
                        0 <= k < records.len() && (#[trigger] records[k]).offset() <= i
                            < records[k].end();
                    assert(k < init.len() && init[k] == records[k]);
                    assert(spec_covered(init, i));
                    assert(i < init[k].end() <= spec_max_end(init) <= prev.len());
                } else {
                    assert(!spec_covered(init, i)) by {
                        if spec_covered(init, i) {
                            let k = choose|k: int|
                                0 <= k < init.len() && (#[trigger] init[k]).offset() <= i
                                    < init[k].end();
                            assert(records[k] == init[k]);
                        }
                    };
                }
            }
        };
        assert forall|k: int| 0 <= k < records.len() implies (#[trigger] records[k]).end()
            <= spec_max_end(records) by {
            if k < init.len() {
                assert(records[k] == init[k]);
            }
        };
    }
}

proof fn lemma_matching_records_apply(source: Seq<u8>, target: Seq<u8>, patch: SpecPatch)
    requires
        spec_expressible(source, target),
        patch.records.all(|r: SpecRecord| spec_record_matches_target(r, target)),
        patch.truncate == if target.len() < source.len() {
            Some(target.len())
        } else {
            None
        },
        forall|i: int|
            0 <= i < min(target.len() as int, MAX_END as int) ==> spec_covered(patch.records, i)
                || !spec_needs_write(source, target, i),
    ensures
        patch.well_formed(),
        spec_apply(source, patch) =~= target,
{
    assert(patch.well_formed()) by {
        assert forall|i: int| 0 <= i < patch.records.len() implies (#[trigger] patch.records[i])
            .well_formed() by {
            assert(spec_record_matches_target(patch.records[i], target));
        };
    };
    lemma_matching_records_pointwise(source, target, patch.records);
    lemma_apply_records_len(source, patch.records);
    lemma_apply_len(source, patch);

    if target.len() > source.len() {
        let last_idx = target.len() - 1;
        assert(last_idx < MAX_END) by {
            if last_idx >= MAX_END {
                assert(source[last_idx] == target[last_idx]);
                assert(last_idx < source.len());
            }
        };
        assert(spec_needs_write(source, target, last_idx));
        assert(spec_covered(patch.records, last_idx));
        let k = choose|k: int|
            0 <= k < patch.records.len() && (#[trigger] patch.records[k]).offset() <= last_idx
                < patch.records[k].end();
        assert(patch.records[k].end() <= spec_max_end(patch.records));
        assert(spec_max_end(patch.records) == target.len());
    }

    let applied = spec_apply(source, patch);
    assert(applied.len() == target.len());
    assert forall|i: int| 0 <= i < target.len() implies applied[i] == target[i] by {
        if i >= MAX_END {
            assert(patch.truncate.is_none());
            lemma_apply_high_offset_preserved(source, patch);
        }
    };
}

spec fn spec_witness_records(target: Seq<u8>, start: nat, end: nat) -> Seq<SpecRecord>
    decreases end - start,
{
    if start >= end || end > target.len() || end > MAX_END {
        Seq::empty()
    } else {
        let clamped = min(start as int, MAX_OFFSET as int) as nat;
        let rec_start = if clamped == EOF_OFFSET as nat {
            (clamped - 1) as nat
        } else {
            clamped
        };
        let rec_end = min(end as int, (rec_start + MAX_RECORD_LEN) as int) as nat;
        seq![
            SpecRecord::Regular {
                offset: rec_start,
                payload: target.subrange(rec_start as int, rec_end as int),
            },
        ] + spec_witness_records(target, rec_end, end)
    }
}

proof fn lemma_witness_records_properties(target: Seq<u8>, start: nat, end: nat)
    requires
        start <= end <= target.len(),
        end <= MAX_END,
    ensures
        spec_witness_records(target, start, end).all(
            |r: SpecRecord| spec_record_matches_target(r, target),
        ),
        forall|i: int| start <= i < end ==> spec_covered(spec_witness_records(target, start, end), i),
    decreases end - start,
{
    if start < end {
        let clamped = min(start as int, MAX_OFFSET as int) as nat;
        let rec_start = if clamped == EOF_OFFSET as nat {
            (clamped - 1) as nat
        } else {
            clamped
        };
        let rec_end = min(end as int, (rec_start + MAX_RECORD_LEN) as int) as nat;
        let head = SpecRecord::Regular {
            offset: rec_start,
            payload: target.subrange(rec_start as int, rec_end as int),
        };
        let tail = spec_witness_records(target, rec_end, end);
        let full = spec_witness_records(target, start, end);
        assert(rec_end > start);
        lemma_witness_records_properties(target, rec_end, end);
        assert(full =~= seq![head] + tail);
        assert forall|k: int| 0 <= k < full.len() implies spec_record_matches_target(
            #[trigger] full[k],
            target,
        ) by {
            if k == 0 {
                assert(full[0] == head);
            } else {
                assert(full[k] == tail[k - 1]);
            }
        };
        assert forall|i: int| start <= i < end implies spec_covered(full, i) by {
            if i < rec_end {
                assert(full[0] == head);
            } else {
                assert(spec_covered(tail, i));
                let k = choose|k: int|
                    0 <= k < tail.len() && (#[trigger] tail[k]).offset() <= i < tail[k].end();
                assert(full[k + 1] == tail[k]);
            }
        };
    }
}

proof fn lemma_expressible_iff_patch_exists(source: Seq<u8>, target: Seq<u8>)
    ensures
        spec_expressible(source, target) <==> exists|patch: SpecPatch|
            #[trigger] patch.well_formed() && spec_apply(source, patch) =~= target,
{
    if spec_expressible(source, target) {
        let scan_end = min(target.len() as int, MAX_END as int) as nat;
        let records = spec_witness_records(target, 0, scan_end);
        let truncate = if target.len() < source.len() {
            Some(target.len())
        } else {
            None
        };
        let patch = SpecPatch { records, truncate };
        lemma_witness_records_properties(target, 0, scan_end);
        lemma_matching_records_apply(source, target, patch);
    }

    if exists|patch: SpecPatch| #[trigger] patch.well_formed() && spec_apply(source, patch) =~= target {
        let patch = choose|patch: SpecPatch|
            #[trigger] patch.well_formed() && spec_apply(source, patch) =~= target;
        lemma_apply_len(source, patch);
        match patch.truncate {
            Some(limit) => {
                assert(target.len() <= limit <= MAX_OFFSET);
            }
            None => {
                lemma_apply_high_offset_preserved(source, patch);
                assert forall|i: int|
                    MAX_END <= i < target.len() implies i < source.len() && source[i]
                        == (#[trigger] target[i]) by {
                    assert(spec_apply(source, patch)[i] == target[i]);
                };
            }
        }
    }
}

}
