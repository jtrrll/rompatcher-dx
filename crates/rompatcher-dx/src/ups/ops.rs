use vstd::prelude::*;

use crate::crc32::crc32;
#[cfg(verus_only)]
use crate::crc32::spec_crc32;
use crate::vlv::{encode_vlv, vlv_encoded_len};
#[cfg(verus_only)]
use crate::vlv::{lemma_encode_vlv_len_bounds, spec_encode_vlv};

#[cfg(verus_only)]
use super::MAX_VLV;
use super::codec::push_u32_le;
use super::error::PatchError;
use super::model::Patch;
#[cfg(verus_only)]
use super::model::{lemma_records_well_formed_push, spec_records_end_pos};
#[cfg(verus_only)]
use super::spec::{
    SpecPatch, SpecRecord, spec_apply, spec_apply_record, spec_apply_records, spec_encode,
    spec_encode_record, spec_encode_records, spec_encode_u32_le, spec_encode_without_patch_crc,
    spec_max_size, spec_pad, spec_records_well_formed,
};
use super::{FOOTER_LEN, MAGIC_HEADER, MIN_PATCH_LEN, isize_max_usize, usize_to_u128};

verus! {

const TERMINATOR_AND_FOOTER_LEN: usize = 1 + FOOTER_LEN;

/// Worst-case wire byte length upper bound for the minimal patch emitted by [`create`].
pub open spec fn spec_create_size_bound(source: Seq<u8>, target: Seq<u8>) -> nat {
    2 * spec_max_size(source.len(), target.len()) + 38
}

/// Whether `(source, target)` is expressible as a UPS patch.
pub open spec fn spec_expressible(source: Seq<u8>, target: Seq<u8>) -> bool {
    &&& source.len() <= MAX_VLV
    &&& target.len() <= MAX_VLV
}

/// Combined XOR mask applied by `records` at ROM byte index `i` starting from cursor `pos`.
pub open spec fn spec_records_xor_mask(pos: nat, records: Seq<SpecRecord>, i: int) -> u8
    decreases records.len(),
{
    if records.len() == 0 {
        0_u8
    } else {
        let r = records[0];
        let start = pos + r.skip;
        let end = start + r.xor_bytes.len();
        let step = if start <= i < end {
            r.xor_bytes[i - start]
        } else {
            0_u8
        };
        step ^ spec_records_xor_mask(end + 1, records.skip(1), i)
    }
}

/// Applies a well-formed UPS patch to an input ROM in either the forward or reverse direction.
///
/// # Errors
///
/// Returns [`PatchError::InputMismatch`] if `input` matches neither source nor target,
/// [`PatchError::CapacityExceeded`] if the output length exceeds `isize::MAX`, or
/// [`PatchError::OutputChecksumMismatch`] if the patched output fails its CRC-32 check.
pub fn apply(input: &[u8], patch: &Patch) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(output) => spec_apply(input@, patch@) == Some(output@),
            Err(_) => match spec_apply(input@, patch@) {
                Some(output) => output.len() > isize::MAX,
                None => true,
            },
        },
{
    proof {
        patch.lemma_well_formed();
    }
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

    let output_size = match usize::try_from(output_size_u64) {
        Ok(size) if size <= isize_max_usize() => size,
        _ => {
            proof {
                let init = Seq::new(output_size_u64 as nat, |i: int| spec_pad(input@, i));
                lemma_apply_records_len(init, 0, patch@.records);
            }
            return Err(PatchError::CapacityExceeded);
        }
    };

    let mut output = init_output(input, output_size);
    apply_records(&mut output, patch);

    let actual_crc = crc32(&output);
    if actual_crc != expected_crc {
        return Err(PatchError::OutputChecksumMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }
    Ok(output)
}

fn apply_record(output: &mut [u8], pos: u128, skip: u64, xor_bytes: &[u8]) -> (next_pos: u128)
    requires
        (pos as nat) + (skip as nat) + xor_bytes@.len() <= u64::MAX,
    ensures
        final(output)@ =~= spec_apply_record(
            old(output)@,
            pos as nat,
            SpecRecord {
                skip: skip as nat,
                xor_bytes: xor_bytes@,
            },
        ),
        next_pos as nat == (pos as nat) + (skip as nat) + xor_bytes@.len() + 1,
{
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves pos + skip <= u64::MAX < u128::MAX"
    )]
    let start = pos + u128::from(skip);
    let output_len = output.len();
    let output_len_u128 = usize_to_u128(output_len);

    if start < output_len_u128 {
        #[expect(
            clippy::as_conversions,
            reason = "Verus proves start < output_len <= usize::MAX"
        )]
        let start_usize = start as usize;
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves start_usize < output_len"
        )]
        let avail = output_len - start_usize;
        let write_len = if xor_bytes.len() < avail {
            xor_bytes.len()
        } else {
            avail
        };
        let ghost before_record = old(output)@;
        let mut idx: usize = 0;
        while idx < write_len
            invariant
                idx <= write_len <= xor_bytes@.len(),
                start_usize + write_len <= output_len,
                output@.len() == output_len,
                before_record.len() == output_len,
                forall|i: int|
                    0 <= i < output_len ==> #[trigger] output@[i] == if start_usize <= i
                        < start_usize + idx {
                        before_record[i] ^ xor_bytes@[i - start_usize]
                    } else {
                        before_record[i]
                    },
            decreases write_len - idx,
        {
            #[expect(
                clippy::arithmetic_side_effects,
                clippy::indexing_slicing,
                reason = "Verus proves start_usize + idx < output.len() and idx < xor_bytes.len()"
            )]
            {
                output[start_usize + idx] ^= xor_bytes[idx];
                idx += 1;
            }
        }
    }

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves start + xor_bytes.len() <= u64::MAX so +1 fits in u128"
    )]
    {
        start + usize_to_u128(xor_bytes.len()) + 1
    }
}

fn apply_records(output: &mut [u8], patch: &Patch)
    ensures
        final(output)@ =~= spec_apply_records(old(output)@, 0, patch@.records),
{
    proof {
        patch.lemma_well_formed();
    }
    let count = patch.record_count();
    let mut pos: u128 = 0;
    let mut idx: usize = 0;
    let ghost init_seq = old(output)@;

    proof {
        assert(patch@.records.skip(0) =~= patch@.records);
    }

    while idx < count
        invariant
            idx <= patch@.records.len(),
            count == patch@.records.len(),
            patch@.well_formed(),
            spec_records_well_formed(
                patch@.records.skip(idx as int),
                pos as nat,
                patch@.max_size(),
            ),
            pos as nat <= patch@.max_size() + 1,
            spec_apply_records(init_seq, 0, patch@.records) =~= spec_apply_records(
                output@,
                pos as nat,
                patch@.records.skip(idx as int),
            ),
        decreases count - idx,
    {
        let skip = patch.record_skip(idx);
        let xor_bytes = patch.record_xor_bytes(idx);
        let ghost rem = patch@.records.skip(idx as int);
        proof {
            assert(rem.len() > 0);
            assert(rem[0] == (SpecRecord { skip: skip as nat, xor_bytes: xor_bytes@ }));
            assert(rem.skip(1) =~= patch@.records.skip((idx + 1) as int));
        }
        pos = apply_record(output, pos, skip, xor_bytes);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < count <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }

    proof {
        assert(patch@.records.skip(patch@.records.len() as int) =~= Seq::empty());
    };
}

/// Creates a minimal reversible UPS patch transforming `source` into `target` (and vice versa).
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if either ROM exceeds `MAX_VLV` or the
/// encoded patch exceeds `isize::MAX`.
pub fn create(source: &[u8], target: &[u8]) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(raw) => exists|patch: SpecPatch| {
                &&& #[trigger] patch.well_formed()
                &&& #[trigger] spec_encode(patch) =~= raw@
                &&& patch.source_size == source@.len()
                &&& patch.target_size == target@.len()
                &&& patch.source_crc32 == spec_crc32(source@)
                &&& patch.target_crc32 == spec_crc32(target@)
                &&& spec_apply(source@, patch) == Some(target@)
                &&& spec_apply(target@, patch) == Some(source@)
                &&& patch.records.all(|r: SpecRecord| r.xor_bytes.len() > 0)
            },
            Err(_) => !spec_expressible(source@, target@)
                || spec_create_size_bound(source@, target@) > isize::MAX,
        },
{
    let Ok(source_size) = u64::try_from(source.len()) else {
        return Err(PatchError::CapacityExceeded);
    };
    let Ok(target_size) = u64::try_from(target.len()) else {
        return Err(PatchError::CapacityExceeded);
    };

    let mut out = Vec::with_capacity(MIN_PATCH_LEN);
    out.extend_from_slice(&MAGIC_HEADER);
    encode_vlv(source_size, &mut out);
    encode_vlv(target_size, &mut out);
    let ghost header_prefix = out@;

    stream_diff_records(source, target, &mut out)?;
    let ghost after_records = out@;

    let source_crc32 = crc32(source);
    let target_crc32 = crc32(target);
    push_u32_le(&mut out, source_crc32);
    push_u32_le(&mut out, target_crc32);
    let ghost body_out = out@;
    let patch_crc = crc32(&out);
    push_u32_le(&mut out, patch_crc);

    proof {
        let records = choose|records: Seq<SpecRecord>| #[trigger] spec_stream_records_valid(
            source@,
            target@,
            header_prefix,
            after_records,
            records,
        );
        let patch = SpecPatch {
            source_size: source@.len(),
            target_size: target@.len(),
            records,
            source_crc32,
            target_crc32,
        };
        assert(patch.well_formed());
        assert(body_out =~= after_records + spec_encode_u32_le(source_crc32) + spec_encode_u32_le(
            target_crc32,
        ));
        assert(body_out =~= spec_encode_without_patch_crc(patch));
        assert(patch_crc == spec_crc32(body_out));
        assert(out@ =~= body_out + spec_encode_u32_le(patch_crc));
        assert(spec_encode(patch) =~= out@);
        assert(spec_init_rom(source@, target@.len()) =~= Seq::new(
            target@.len(),
            |i: int| spec_pad(source@, i),
        ));
        assert(spec_init_rom(target@, source@.len()) =~= Seq::new(
            source@.len(),
            |i: int| spec_pad(target@, i),
        ));
        assert(spec_apply(source@, patch) == Some(target@));
        assert(spec_apply(target@, patch) == Some(source@));
    }

    Ok(out)
}

fn emit_xor_bytes(
    source: &[u8],
    target: &[u8],
    min_len: usize,
    start: usize,
    end: usize,
    out: &mut Vec<u8>,
)
    requires
        min_len == if source@.len() <= target@.len() {
            source@.len()
        } else {
            target@.len()
        },
        start < end <= spec_max_size(source@.len(), target@.len()),
    ensures
        final(out)@ =~= old(out)@ + Seq::new(
            (end - start) as nat,
            |k: int| spec_pad(source@, start + k) ^ spec_pad(target@, start + k),
        ),
{
    let ghost base = old(out)@;
    let overlap_end = if end < min_len {
        end
    } else {
        min_len
    };
    let mut idx = start;
    while idx < overlap_end
        invariant
            start <= idx <= end,
            idx <= min_len ==> idx <= overlap_end,
            overlap_end == if end < min_len {
                end as nat
            } else {
                min_len as nat
            },
            min_len <= source@.len() && min_len <= target@.len(),
            out@.len() == base.len() + (idx - start),
            out@.take(base.len() as int) =~= base,
            forall|k: int|
                0 <= k < (idx - start) ==> #[trigger] out@[base.len() + k] == (spec_pad(
                    source@,
                    start + k,
                ) ^ spec_pad(target@, start + k)),
        decreases overlap_end - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < overlap_end <= min_len <= source.len() and target.len()"
        )]
        let diff = source[idx] ^ target[idx];
        out.push(diff);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < overlap_end <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }

    let ghost after_overlap = out@;
    if idx < end {
        let longer = if source.len() >= target.len() {
            source
        } else {
            target
        };
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves min_len <= idx < end <= max_size == longer.len()"
        )]
        out.extend_from_slice(&longer[idx..end]);
    }

    proof {
        let expected = base + Seq::new(
            (end - start) as nat,
            |k: int| spec_pad(source@, start + k) ^ spec_pad(target@, start + k),
        );
        assert(out@.len() == expected.len());
        assert forall|j: int| 0 <= j < out@.len() implies #[trigger] out@[j] == expected[j] by {
            if j < base.len() {
                assert(out@[j] == after_overlap[j]);
                assert(after_overlap[j] == base[j]);
            } else if j < after_overlap.len() {
                let k = j - base.len();
                assert(out@[j] == after_overlap[base.len() + k]);
            } else {
                let k = j - base.len();
                let pos = start + k;
                let longer = if source@.len() >= target@.len() {
                    source@
                } else {
                    target@
                };
                let lb = longer[pos];
                assert((lb ^ 0_u8) == lb && (0_u8 ^ lb) == lb) by (bit_vector);
            }
        };
    };
}

const fn scan_diff_end(
    source: &[u8],
    target: &[u8],
    min_len: usize,
    max_size: usize,
    start: usize,
) -> (end: usize)
    requires
        min_len == if source@.len() <= target@.len() {
            source@.len()
        } else {
            target@.len()
        },
        max_size == spec_max_size(source@.len(), target@.len()),
        start < max_size,
        spec_pad(source@, start as int) != spec_pad(target@, start as int),
    ensures
        start < end <= max_size,
        end < max_size ==> spec_pad(source@, end as int) == spec_pad(target@, end as int),
        forall|i: int| (start as int) <= i < end ==> spec_pad(source@, i) != spec_pad(target@, i),
{
    let mut end = start;
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves end < min_len <= source.len() and target.len()"
    )]
    while end < min_len && source[end] != target[end]
        invariant
            start <= end <= max_size,
            min_len <= source@.len() && min_len <= target@.len() && min_len <= max_size,
            forall|i: int|
                (start as int) <= i < end ==> spec_pad(source@, i) != spec_pad(target@, i),
        decreases min_len - end,
    {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves end < min_len <= usize::MAX"
        )]
        {
            end += 1;
        }
    }

    if end >= min_len {
        let longer = if source.len() >= target.len() {
            source
        } else {
            target
        };
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves end < max_size == longer.len()"
        )]
        while end < max_size && longer[end] != 0
            invariant
                start <= end <= max_size,
                min_len <= end,
                longer@.len() == max_size,
                forall|i: int|
                    (min_len as int) <= i < max_size ==> (spec_pad(source@, i) != spec_pad(
                        target@,
                        i,
                    ) <==> longer@[i] != 0_u8),
                forall|i: int|
                    (start as int) <= i < end ==> spec_pad(source@, i) != spec_pad(target@, i),
            decreases max_size - end,
        {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "Verus proves end < max_size <= usize::MAX"
            )]
            {
                end += 1;
            }
        }
    }

    end
}

const fn scan_diff_start(
    source: &[u8],
    target: &[u8],
    min_len: usize,
    max_size: usize,
    cursor: usize,
) -> (start: usize)
    requires
        min_len == if source@.len() <= target@.len() {
            source@.len()
        } else {
            target@.len()
        },
        max_size == spec_max_size(source@.len(), target@.len()),
        cursor < max_size,
    ensures
        cursor <= start <= max_size,
        forall|i: int| (cursor as int) <= i < start ==> spec_pad(source@, i) == spec_pad(target@, i),
        start < max_size ==> spec_pad(source@, start as int) != spec_pad(target@, start as int),
{
    let mut start = cursor;
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves start < min_len <= source.len() and target.len()"
    )]
    while start < min_len && source[start] == target[start]
        invariant
            cursor <= start <= max_size,
            min_len <= source@.len() && min_len <= target@.len() && min_len <= max_size,
            forall|i: int|
                (cursor as int) <= i < start ==> spec_pad(source@, i) == spec_pad(target@, i),
        decreases min_len - start,
    {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves start < min_len <= usize::MAX"
        )]
        {
            start += 1;
        }
    }

    if start >= min_len {
        let longer = if source.len() >= target.len() {
            source
        } else {
            target
        };
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves start < max_size == longer.len()"
        )]
        while start < max_size && longer[start] == 0
            invariant
                cursor <= start <= max_size,
                min_len <= start,
                longer@.len() == max_size,
                forall|i: int|
                    (min_len as int) <= i < max_size ==> (spec_pad(source@, i) == spec_pad(
                        target@,
                        i,
                    ) <==> longer@[i] == 0_u8),
                forall|i: int|
                    (cursor as int) <= i < start ==> spec_pad(source@, i) == spec_pad(target@, i),
            decreases max_size - start,
        {
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "Verus proves start < max_size <= usize::MAX"
            )]
            {
                start += 1;
            }
        }
    }

    start
}

fn init_output(input: &[u8], output_size: usize) -> (output: Vec<u8>)
    ensures
        output@ =~= Seq::new(output_size as nat, |i: int| spec_pad(input@, i)),
{
    let copy_len = if input.len() < output_size {
        input.len()
    } else {
        output_size
    };
    let mut output = Vec::with_capacity(output_size);
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves copy_len <= input.len()"
    )]
    output.extend_from_slice(&input[..copy_len]);
    let ghost copied = output@;
    output.resize(output_size, 0);
    proof {
        assert forall|i: int| 0 <= i < output_size implies output@[i] == spec_pad(input@, i) by {
            if i < copy_len {
                assert(output@[i] == copied[i]);
                assert(copied[i] == input@[i]);
            }
        };
    }
    output
}

proof fn lemma_apply_records_eq_xor_mask(
    output: Seq<u8>,
    pos: nat,
    records: Seq<SpecRecord>,
    i: int,
)
    requires
        0 <= i < output.len(),
    ensures
        spec_apply_records(output, pos, records).len() == output.len(),
        spec_apply_records(output, pos, records)[i] == (output[i] ^ spec_records_xor_mask(
            pos,
            records,
            i,
        )),
    decreases records.len(),
{
    if records.len() == 0 {
        let b = output[i];
        assert((b ^ 0_u8) == b) by (bit_vector);
    } else {
        let r = records[0];
        let start = pos + r.skip;
        let end = start + r.xor_bytes.len();
        let next_output = spec_apply_record(output, pos, r);
        let step = if start <= i < end {
            r.xor_bytes[i - start]
        } else {
            0_u8
        };
        let b = output[i];
        assert(next_output[i] == (b ^ step)) by {
            if !(start <= i < end) {
                assert((b ^ 0_u8) == b) by (bit_vector);
            }
        };
        lemma_apply_records_eq_xor_mask(next_output, end + 1, records.skip(1), i);
        let tail_mask = spec_records_xor_mask(end + 1, records.skip(1), i);
        assert(((b ^ step) ^ tail_mask) == (b ^ (step ^ tail_mask))) by (bit_vector);
    }
}

proof fn lemma_apply_records_len(output: Seq<u8>, pos: nat, records: Seq<SpecRecord>)
    ensures
        spec_apply_records(output, pos, records).len() == output.len(),
    decreases records.len(),
{
    if records.len() > 0 {
        let r = records[0];
        let next_output = spec_apply_record(output, pos, r);
        let next_pos = pos + r.skip + r.xor_bytes.len() + 1;
        lemma_apply_records_len(next_output, next_pos, records.skip(1));
    }
}

proof fn lemma_apply_records_push(
    output: Seq<u8>,
    pos: nat,
    records: Seq<SpecRecord>,
    record: SpecRecord,
)
    ensures
        spec_apply_records(output, pos, records.push(record)) =~= spec_apply_record(
            spec_apply_records(output, pos, records),
            spec_records_end_pos(records, pos),
            record,
        ),
    decreases records.len(),
{
    if records.len() == 0 {
        let next_output = spec_apply_record(output, pos, record);
        let next_pos = pos + record.skip + record.xor_bytes.len() + 1;
        assert(records.push(record).len() == 1);
        assert(records.push(record)[0] == record);
        assert(records.push(record).skip(1) =~= Seq::empty());
        assert(spec_apply_records(next_output, next_pos, Seq::empty()) == next_output);
    } else {
        let r = records[0];
        let next_output = spec_apply_record(output, pos, r);
        let next_pos = pos + r.skip + r.xor_bytes.len() + 1;
        assert(records.push(record)[0] == r);
        assert(records.push(record).skip(1) =~= records.skip(1).push(record));
        lemma_apply_records_push(next_output, next_pos, records.skip(1), record);
    }
}

proof fn lemma_diff_finish(
    source: Seq<u8>,
    target: Seq<u8>,
    init_fwd: Seq<u8>,
    init_rev: Seq<u8>,
    records: Seq<SpecRecord>,
    cursor: nat,
    max_size: nat,
)
    requires
        max_size == spec_max_size(source.len(), target.len()),
        spec_apply_records(init_fwd, 0, records).len() == target.len(),
        spec_apply_records(init_rev, 0, records).len() == source.len(),
        forall|i: int| cursor <= i < max_size ==> spec_pad(source, i) == spec_pad(target, i),
        forall|i: int|
            0 <= i < target.len() ==> (#[trigger] spec_apply_records(init_fwd, 0, records)[i])
                == if i < cursor {
                target[i]
            } else {
                spec_pad(source, i)
            },
        forall|i: int|
            0 <= i < source.len() ==> (#[trigger] spec_apply_records(init_rev, 0, records)[i])
                == if i < cursor {
                source[i]
            } else {
                spec_pad(target, i)
            },
    ensures
        spec_apply_records(init_fwd, 0, records) =~= target,
        spec_apply_records(init_rev, 0, records) =~= source,
{
    lemma_diff_finish_dir(source, target, init_fwd, records, cursor, max_size);
    lemma_diff_finish_dir(target, source, init_rev, records, cursor, max_size);
}

proof fn lemma_diff_finish_dir(
    from: Seq<u8>,
    to: Seq<u8>,
    init: Seq<u8>,
    records: Seq<SpecRecord>,
    cursor: nat,
    max_size: nat,
)
    requires
        max_size == spec_max_size(from.len(), to.len()),
        spec_apply_records(init, 0, records).len() == to.len(),
        forall|i: int| cursor <= i < max_size ==> spec_pad(from, i) == spec_pad(to, i),
        forall|i: int|
            0 <= i < to.len() ==> (#[trigger] spec_apply_records(init, 0, records)[i]) == if i
                < cursor {
                to[i]
            } else {
                spec_pad(from, i)
            },
    ensures
        spec_apply_records(init, 0, records) =~= to,
{
    assert forall|i: int|
        0 <= i < to.len() implies (#[trigger] spec_apply_records(init, 0, records)[i]) == to[i] by {
        if i >= cursor {
            assert(spec_pad(from, i) == spec_pad(to, i));
        }
    };
}

proof fn lemma_diff_step_dir(
    from: Seq<u8>,
    to: Seq<u8>,
    init: Seq<u8>,
    old_records: Seq<SpecRecord>,
    new_records: Seq<SpecRecord>,
    spec_r: SpecRecord,
    cursor: nat,
    start: nat,
    end: nat,
    max_size: nat,
)
    requires
        max_size == spec_max_size(from.len(), to.len()),
        cursor <= start < end <= max_size,
        new_records =~= old_records.push(spec_r),
        cursor == spec_records_end_pos(old_records, 0),
        spec_r.skip == start - cursor,
        spec_r.xor_bytes.len() == end - start,
        forall|i: int| cursor <= i < start ==> spec_pad(from, i) == spec_pad(to, i),
        end < max_size ==> spec_pad(from, end as int) == spec_pad(to, end as int),
        forall|k: int|
            0 <= k < spec_r.xor_bytes.len() ==> spec_r.xor_bytes[k] == (spec_pad(from, start + k)
                ^ spec_pad(to, start + k)),
        spec_apply_records(init, 0, old_records).len() == to.len(),
        forall|i: int|
            0 <= i < to.len() ==> (#[trigger] spec_apply_records(init, 0, old_records)[i]) == if i
                < cursor {
                to[i]
            } else {
                spec_pad(from, i)
            },
    ensures
        spec_apply_records(init, 0, new_records).len() == to.len(),
        forall|i: int|
            0 <= i < to.len() ==> (#[trigger] spec_apply_records(init, 0, new_records)[i]) == if i
                < end + 1 {
                to[i]
            } else {
                spec_pad(from, i)
            },
{
    lemma_apply_records_push(init, 0, old_records, spec_r);
    let old_out = spec_apply_records(init, 0, old_records);
    let new_out = spec_apply_records(init, 0, new_records);
    assert forall|i: int|
        0 <= i < to.len() implies (#[trigger] new_out[i]) == if i < end + 1 {
        to[i]
    } else {
        spec_pad(from, i)
    } by {
        if start <= i < end {
            let f_byte = spec_pad(from, i);
            let t_byte = spec_pad(to, i);
            assert(old_out[i] == f_byte);
            assert(spec_r.xor_bytes[i - start] == (f_byte ^ t_byte));
            assert((f_byte ^ (f_byte ^ t_byte)) == t_byte) by (bit_vector);
        } else if cursor <= i < start {
            assert(spec_pad(from, i) == spec_pad(to, i));
        } else if i == end {
            assert(end < max_size);
            assert(spec_pad(from, i) == spec_pad(to, i));
        }
    };
}

proof fn lemma_diff_step(
    source: Seq<u8>,
    target: Seq<u8>,
    init_fwd: Seq<u8>,
    init_rev: Seq<u8>,
    old_records: Seq<SpecRecord>,
    new_records: Seq<SpecRecord>,
    spec_r: SpecRecord,
    cursor: nat,
    end: nat,
    max_size: nat,
)
    requires
        max_size == spec_max_size(source.len(), target.len()),
        cursor <= cursor + spec_r.skip < end <= max_size,
        new_records =~= old_records.push(spec_r),
        spec_r.xor_bytes.len() == end - (cursor + spec_r.skip),
        forall|i: int|
            cursor <= i < cursor + spec_r.skip ==> spec_pad(source, i) == spec_pad(target, i),
        end < max_size ==> spec_pad(source, end as int) == spec_pad(target, end as int),
        forall|i: int|
            cursor + spec_r.skip <= i < end ==> spec_pad(source, i) != spec_pad(target, i),
        forall|k: int|
            0 <= k < spec_r.xor_bytes.len() ==> spec_r.xor_bytes[k] == (spec_pad(
                source,
                cursor + spec_r.skip + k,
            ) ^ spec_pad(target, cursor + spec_r.skip + k)),
        spec_records_well_formed(old_records, 0, max_size),
        cursor == spec_records_end_pos(old_records, 0),
        old_records.all(|r: SpecRecord| r.xor_bytes.len() > 0),
        spec_encode_records(old_records).len() <= 2 * cursor,
        spec_apply_records(init_fwd, 0, old_records).len() == target.len(),
        spec_apply_records(init_rev, 0, old_records).len() == source.len(),
        forall|i: int|
            0 <= i < target.len() ==> (#[trigger] spec_apply_records(
                init_fwd,
                0,
                old_records,
            )[i]) == if i < cursor {
                target[i]
            } else {
                spec_pad(source, i)
            },
        forall|i: int|
            0 <= i < source.len() ==> (#[trigger] spec_apply_records(
                init_rev,
                0,
                old_records,
            )[i]) == if i < cursor {
                source[i]
            } else {
                spec_pad(target, i)
            },
    ensures
        spec_records_well_formed(new_records, 0, max_size),
        end + 1 == spec_records_end_pos(new_records, 0),
        new_records.all(|r: SpecRecord| r.xor_bytes.len() > 0),
        spec_encode_records(new_records).len() <= 2 * (end + 1),
        spec_apply_records(init_fwd, 0, new_records).len() == target.len(),
        spec_apply_records(init_rev, 0, new_records).len() == source.len(),
        forall|i: int|
            0 <= i < target.len() ==> (#[trigger] spec_apply_records(
                init_fwd,
                0,
                new_records,
            )[i]) == if i < end + 1 {
                target[i]
            } else {
                spec_pad(source, i)
            },
        forall|i: int|
            0 <= i < source.len() ==> (#[trigger] spec_apply_records(
                init_rev,
                0,
                new_records,
            )[i]) == if i < end + 1 {
                source[i]
            } else {
                spec_pad(target, i)
            },
{
    let start = cursor + spec_r.skip;
    assert(spec_r.xor_bytes.all(|b: u8| b != 0_u8)) by {
        assert forall|k: int| 0 <= k < spec_r.xor_bytes.len() implies spec_r.xor_bytes[k]
            != 0_u8 by {
            let lhs = spec_pad(source, start + k);
            let rhs = spec_pad(target, start + k);
            assert(lhs != rhs ==> (lhs ^ rhs) != 0_u8) by (bit_vector);
        };
    };
    lemma_records_well_formed_push(old_records, 0, max_size, spec_r);
    assert(new_records.drop_last() =~= old_records);
    lemma_encode_vlv_len_bounds(spec_r.skip);
    assert(new_records.all(|r: SpecRecord| r.xor_bytes.len() > 0)) by {
        assert forall|idx: int|
            0 <= idx < new_records.len() implies (#[trigger] new_records[idx]).xor_bytes.len()
            > 0 by {
            if idx < old_records.len() {
                assert(new_records[idx] == old_records[idx]);
            }
        };
    };

    lemma_diff_step_dir(
        source,
        target,
        init_fwd,
        old_records,
        new_records,
        spec_r,
        cursor,
        start,
        end,
        max_size,
    );
    assert forall|k: int| 0 <= k < spec_r.xor_bytes.len() implies spec_r.xor_bytes[k] == (spec_pad(
        target,
        start + k,
    ) ^ spec_pad(source, start + k)) by {
        let s_byte = spec_pad(source, start + k);
        let t_byte = spec_pad(target, start + k);
        assert((s_byte ^ t_byte) == (t_byte ^ s_byte)) by (bit_vector);
    };
    lemma_diff_step_dir(
        target,
        source,
        init_rev,
        old_records,
        new_records,
        spec_r,
        cursor,
        start,
        end,
        max_size,
    );
}

/// Proves unconditional reversibility for any same-size or growing UPS patch application.
pub proof fn lemma_spec_apply_growing_reversible(
    input: Seq<u8>,
    output: Seq<u8>,
    patch: SpecPatch,
)
    requires
        spec_apply(input, patch) == Some(output),
        input.len() <= output.len(),
    ensures
        spec_apply(output, patch) == Some(input),
{
    lemma_spec_apply_reversible(input, output, patch);
}

/// Proves general reversibility of UPS patch application: whenever `spec_apply(input, patch)`
/// produces `output` and any truncated tail bytes of `input` match the patch's XOR mask,
/// applying the same `patch` to `output` restores `input`.
pub proof fn lemma_spec_apply_reversible(input: Seq<u8>, output: Seq<u8>, patch: SpecPatch)
    requires
        spec_apply(input, patch) == Some(output),
        forall|i: int|
            output.len() <= i < input.len() ==> #[trigger] input[i] == spec_records_xor_mask(
                0,
                patch.records,
                i,
            ),
    ensures
        spec_apply(output, patch) == Some(input),
{
    let input_crc = spec_crc32(input);
    let (output_size, expected_crc) =
        if input.len() == patch.source_size && input_crc == patch.source_crc32 {
            (patch.target_size, patch.target_crc32)
        } else {
            (patch.source_size, patch.source_crc32)
        };
    let init_fwd = Seq::new(output_size, |i: int| spec_pad(input, i));
    assert(output =~= spec_apply_records(init_fwd, 0, patch.records));
    lemma_apply_records_len(init_fwd, 0, patch.records);
    assert(output.len() == output_size);
    assert(spec_crc32(output) == expected_crc);

    let init_rev = Seq::new(input.len(), |i: int| spec_pad(output, i));
    let reversed = spec_apply_records(init_rev, 0, patch.records);
    lemma_apply_records_len(init_rev, 0, patch.records);
    assert forall|i: int| 0 <= i < input.len() implies reversed[i] == input[i] by {
        lemma_apply_records_eq_xor_mask(init_rev, 0, patch.records, i);
        let mask = spec_records_xor_mask(0, patch.records, i);
        if i < output.len() {
            lemma_apply_records_eq_xor_mask(init_fwd, 0, patch.records, i);
            let inp = input[i];
            assert(init_fwd[i] == inp);
            assert(output[i] == (inp ^ mask));
            assert(init_rev[i] == output[i]);
            assert(((inp ^ mask) ^ mask) == inp) by (bit_vector);
        } else {
            assert(init_rev[i] == 0_u8);
            assert((0_u8 ^ mask) == mask) by (bit_vector);
        }
    };
    assert(reversed =~= input);
}

const fn fits_with_footer(current_len: usize, skip_len: usize, xor_len: usize) -> (fits: bool)
    ensures
        fits <==> (current_len as nat) + (skip_len as nat) + (xor_len as nat)
            + (TERMINATOR_AND_FOOTER_LEN as nat) <= isize::MAX,
{
    let Some(after_skip) = current_len.checked_add(skip_len) else {
        return false;
    };
    let Some(after_xor) = after_skip.checked_add(xor_len) else {
        return false;
    };
    let Some(with_footer) = after_xor.checked_add(TERMINATOR_AND_FOOTER_LEN) else {
        return false;
    };
    with_footer <= isize_max_usize()
}

spec fn spec_diff_record(
    source: Seq<u8>,
    target: Seq<u8>,
    start_from: nat,
    start: nat,
    end: nat,
) -> SpecRecord {
    SpecRecord {
        skip: (start - start_from) as nat,
        xor_bytes: Seq::new(
            (end - start) as nat,
            |k: int| spec_pad(source, start + k) ^ spec_pad(target, start + k),
        ),
    }
}

spec fn spec_min_size(a: nat, b: nat) -> nat {
    if a <= b {
        a
    } else {
        b
    }
}

spec fn spec_stream_inv(
    source: Seq<u8>,
    target: Seq<u8>,
    prefix: Seq<u8>,
    out: Seq<u8>,
    records: Seq<SpecRecord>,
    cursor: nat,
    min_len: usize,
    max_size: usize,
) -> bool {
    &&& min_len == spec_min_size(source.len(), target.len())
    &&& max_size == spec_max_size(source.len(), target.len())
    &&& max_size <= MAX_VLV
    &&& cursor <= max_size + 1
    &&& prefix.len() <= 24
    &&& out =~= prefix + spec_encode_records(records)
    &&& spec_records_well_formed(records, 0, max_size as nat)
    &&& records.all(|r: SpecRecord| r.xor_bytes.len() > 0)
    &&& spec_encode_records(records).len() <= 2 * cursor
    &&& spec_apply_records(spec_init_rom(source, target.len()), 0, records).len() == target.len()
    &&& spec_apply_records(spec_init_rom(target, source.len()), 0, records).len() == source.len()
}

spec fn spec_stream_progress(
    source: Seq<u8>,
    target: Seq<u8>,
    records: Seq<SpecRecord>,
    cursor: nat,
) -> bool {
    let init_fwd = spec_init_rom(source, target.len());
    let init_rev = spec_init_rom(target, source.len());
    &&& cursor == spec_records_end_pos(records, 0)
    &&& forall|i: int|
        0 <= i < target.len() ==> (#[trigger] spec_apply_records(init_fwd, 0, records)[i]) == if i
            < cursor {
            target[i]
        } else {
            spec_pad(source, i)
        }
    &&& forall|i: int|
        0 <= i < source.len() ==> (#[trigger] spec_apply_records(init_rev, 0, records)[i]) == if i
            < cursor {
            source[i]
        } else {
            spec_pad(target, i)
        }
}

fn emit_diff_record(
    source: &[u8],
    target: &[u8],
    min_len: usize,
    start_from: usize,
    start: usize,
    end: usize,
    out: &mut Vec<u8>,
) -> (result: Result<(), PatchError>)
    requires
        min_len == if source@.len() <= target@.len() {
            source@.len()
        } else {
            target@.len()
        },
        start_from <= start < end <= spec_max_size(source@.len(), target@.len()),
        spec_max_size(source@.len(), target@.len()) <= MAX_VLV,
    ensures
        match result {
            Ok(()) => {
                let spec_r = SpecRecord {
                    skip: (start - start_from) as nat,
                    xor_bytes: Seq::new(
                        (end - start) as nat,
                        |k: int| spec_pad(source@, start + k) ^ spec_pad(target@, start + k),
                    ),
                };
                final(out)@ =~= old(out)@ + spec_encode_record(spec_r)
            }
            Err(_) => {
                let skip = (start - start_from) as nat;
                old(out)@.len() + spec_encode_vlv(skip).len() + ((end - start) as nat) + (
                    TERMINATOR_AND_FOOTER_LEN as nat
                ) > isize::MAX
            }
        },
{
    #[expect(
        clippy::arithmetic_side_effects,
        clippy::as_conversions,
        reason = "Verus proves start_from <= start < end <= max_size <= u64::MAX"
    )]
    let (skip, xor_len) = ((start - start_from) as u64, end - start);
    let skip_len = vlv_encoded_len(skip);
    if !fits_with_footer(out.len(), skip_len, xor_len) {
        return Err(PatchError::CapacityExceeded);
    }

    encode_vlv(skip, out);
    emit_xor_bytes(source, target, min_len, start, end, out);
    out.push(0);
    Ok(())
}

spec fn spec_init_rom(input: Seq<u8>, len: nat) -> Seq<u8> {
    Seq::new(len, |i: int| spec_pad(input, i))
}

spec fn spec_stream_records_valid(
    source: Seq<u8>,
    target: Seq<u8>,
    prefix: Seq<u8>,
    out: Seq<u8>,
    records: Seq<SpecRecord>,
) -> bool {
    &&& spec_records_well_formed(records, 0, spec_max_size(source.len(), target.len()))
    &&& records.all(|r: SpecRecord| r.xor_bytes.len() > 0)
    &&& out =~= prefix + spec_encode_records(records)
    &&& spec_apply_records(spec_init_rom(source, target.len()), 0, records) =~= target
    &&& spec_apply_records(spec_init_rom(target, source.len()), 0, records) =~= source
}

fn stream_diff_records(
    source: &[u8],
    target: &[u8],
    out: &mut Vec<u8>,
) -> (result: Result<(), PatchError>)
    requires
        spec_expressible(source@, target@),
        old(out)@ =~= MAGIC_HEADER@ + spec_encode_vlv(source@.len()) + spec_encode_vlv(
            target@.len(),
        ),
    ensures
        match result {
            Ok(()) => exists|records: Seq<SpecRecord>| #[trigger] spec_stream_records_valid(
                source@,
                target@,
                old(out)@,
                final(out)@,
                records,
            ),
            Err(_) => spec_create_size_bound(source@, target@) > isize::MAX,
        },
{
    let (min_len, max_size) = if source.len() <= target.len() {
        (source.len(), target.len())
    } else {
        (target.len(), source.len())
    };
    let max_size_u128 = usize_to_u128(max_size);

    let ghost prefix = old(out)@;
    let ghost mut records: Seq<SpecRecord> = Seq::empty();
    let mut cursor: u128 = 0;

    proof {
        lemma_encode_vlv_len_bounds(source@.len());
        lemma_encode_vlv_len_bounds(target@.len());
        assert(spec_encode_records(records) =~= Seq::empty());
        assert(spec_apply_records(spec_init_rom(source@, target@.len()), 0, records)
            =~= spec_init_rom(source@, target@.len()));
        assert(spec_apply_records(spec_init_rom(target@, source@.len()), 0, records)
            =~= spec_init_rom(target@, source@.len()));
    }

    while cursor < max_size_u128
        invariant_except_break
            spec_stream_progress(source@, target@, records, cursor as nat),
        invariant
            max_size_u128 as nat == max_size as nat,
            spec_stream_inv(
                source@,
                target@,
                prefix,
                out@,
                records,
                cursor as nat,
                min_len,
                max_size,
            ),
        ensures
            spec_apply_records(spec_init_rom(source@, target@.len()), 0, records) =~= target@,
            spec_apply_records(spec_init_rom(target@, source@.len()), 0, records) =~= source@,
        decreases (max_size_u128 + 1) - cursor,
    {
        #[expect(
            clippy::as_conversions,
            reason = "Verus proves cursor < max_size <= usize::MAX"
        )]
        let start_from = cursor as usize;
        let start = scan_diff_start(source, target, min_len, max_size, start_from);
        if start == max_size {
            proof {
                lemma_diff_finish(
                    source@,
                    target@,
                    spec_init_rom(source@, target@.len()),
                    spec_init_rom(target@, source@.len()),
                    records,
                    cursor as nat,
                    max_size as nat,
                );
            }
            break;
        }
        let end = scan_diff_end(source, target, min_len, max_size, start);
        let ghost spec_r = spec_diff_record(
            source@,
            target@,
            start_from as nat,
            start as nat,
            end as nat,
        );
        let ghost new_records = records.push(spec_r);
        proof {
            lemma_diff_step(
                source@,
                target@,
                spec_init_rom(source@, target@.len()),
                spec_init_rom(target@, source@.len()),
                records,
                new_records,
                spec_r,
                cursor as nat,
                end as nat,
                max_size as nat,
            );
            assert(new_records.drop_last() =~= records);
        }

        emit_diff_record(source, target, min_len, start_from, start, end, out)?;

        proof {
            assert(out@ =~= prefix + spec_encode_records(new_records));
            records = new_records;
        }

        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves end <= max_size <= u64::MAX so +1 fits in u128"
        )]
        {
            cursor = usize_to_u128(end) + 1;
        }
    }

    proof {
        assert(spec_stream_records_valid(source@, target@, prefix, out@, records));
    }
    Ok(())
}

}
