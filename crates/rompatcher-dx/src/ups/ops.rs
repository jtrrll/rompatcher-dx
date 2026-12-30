use vstd::prelude::*;

use crate::crc32::crc32;
#[cfg(verus_only)]
use crate::crc32::spec_crc32;
#[cfg(verus_only)]
use crate::vlv::lemma_encode_vlv_len_bounds;

#[cfg(verus_only)]
use super::MAX_VLV;
use super::codec::encode;
use super::error::PatchError;
use super::model::{Patch, Record};
#[cfg(verus_only)]
use super::model::{lemma_records_well_formed_push, spec_records, spec_records_end_pos};
#[cfg(verus_only)]
use super::spec::{
    SpecPatch, SpecRecord, spec_apply, spec_apply_record, spec_apply_records, spec_encode,
    spec_encode_records, spec_max_size, spec_pad, spec_records_well_formed,
};
use super::{isize_max_usize, usize_to_u128};

verus! {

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

fn apply_record(output: &mut [u8], pos: u128, record: &Record) -> (next_pos: u128)
    requires
        (pos as nat) + record.spec_view().skip + record.spec_view().xor_bytes.len() <= u64::MAX,
    ensures
        final(output)@ =~= spec_apply_record(old(output)@, pos as nat, record.spec_view()),
        next_pos as nat == (pos as nat) + record.spec_view().skip
            + record.spec_view().xor_bytes.len() + 1,
{
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves pos + record.skip() <= u64::MAX < u128::MAX"
    )]
    let start = pos + u128::from(record.skip());
    let xor_bytes = record.xor_bytes();
    let output_len = output.len();
    let output_len_u128 = usize_to_u128(output_len);
    let ghost before_record = old(output)@;

    let mut idx: usize = 0;
    let mut write_pos = start;
    while idx < xor_bytes.len()
        invariant
            idx <= xor_bytes@.len(),
            write_pos == start + (idx as u128),
            (start as nat) + xor_bytes@.len() <= u64::MAX,
            output@.len() == output_len,
            output_len_u128 as nat == output_len as nat,
            before_record.len() == output_len,
            forall|i: int|
                0 <= i < output_len ==> #[trigger] output@[i] == if start <= i < start + idx {
                    before_record[i] ^ xor_bytes@[i - start]
                } else {
                    before_record[i]
                },
        decreases xor_bytes@.len() - idx,
    {
        if write_pos < output_len_u128 {
            #[expect(
                clippy::as_conversions,
                reason = "Verus proves write_pos < output_len <= usize::MAX"
            )]
            let out_idx = write_pos as usize;
            #[expect(
                clippy::indexing_slicing,
                reason = "Verus proves out_idx < output.len() and idx < xor_bytes.len()"
            )]
            {
                output[out_idx] ^= xor_bytes[idx];
            }
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < xor_bytes.len() <= usize::MAX and write_pos < u64::MAX"
        )]
        {
            write_pos += 1;
            idx += 1;
        }
    }

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves write_pos <= u64::MAX so +1 fits in u128"
    )]
    let next_pos = write_pos + 1;
    next_pos
}

fn apply_records(output: &mut [u8], patch: &Patch)
    ensures
        final(output)@ =~= spec_apply_records(old(output)@, 0, patch@.records),
{
    proof {
        patch.lemma_well_formed();
    }
    let records = patch.records();
    let mut pos: u128 = 0;
    let mut idx: usize = 0;
    let ghost init_seq = old(output)@;

    proof {
        assert(spec_records(records@).skip(0) =~= spec_records(records@));
    }

    while idx < records.len()
        invariant
            idx <= records@.len(),
            patch@.well_formed(),
            spec_records_well_formed(
                spec_records(records@).skip(idx as int),
                pos as nat,
                patch@.max_size(),
            ),
            pos as nat <= patch@.max_size() + 1,
            spec_apply_records(init_seq, 0, patch@.records) =~= spec_apply_records(
                output@,
                pos as nat,
                spec_records(records@).skip(idx as int),
            ),
        decreases records@.len() - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < records.len()"
        )]
        let record = &records[idx];
        let ghost rem = spec_records(records@).skip(idx as int);
        proof {
            assert(rem.len() > 0);
            assert(rem[0] == record.spec_view());
            assert(rem.skip(1) =~= spec_records(records@).skip((idx + 1) as int));
        }
        pos = apply_record(output, pos, record);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < records.len() <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }

    proof {
        assert(spec_records(records@).skip(records@.len() as int) =~= Seq::empty());
    };
}

fn build_diff_records(source: &[u8], target: &[u8]) -> (records: Vec<Record>)
    requires
        spec_expressible(source@, target@),
    ensures
        spec_records_well_formed(
            spec_records(records@),
            0,
            spec_max_size(source@.len(), target@.len()),
        ),
        spec_records(records@).all(|r: SpecRecord| r.xor_bytes.len() > 0),
        spec_encode_records(spec_records(records@)).len() <= 2 * spec_max_size(
            source@.len(),
            target@.len(),
        ) + 2,
        spec_apply_records(
            Seq::new(target@.len(), |i: int| spec_pad(source@, i)),
            0,
            spec_records(records@),
        ) =~= target@,
        spec_apply_records(
            Seq::new(source@.len(), |i: int| spec_pad(target@, i)),
            0,
            spec_records(records@),
        ) =~= source@,
{
    let max_size = if source.len() >= target.len() {
        source.len()
    } else {
        target.len()
    };
    let max_size_u128 = usize_to_u128(max_size);

    let ghost init_fwd = Seq::new(target@.len(), |i: int| spec_pad(source@, i));
    let ghost init_rev = Seq::new(source@.len(), |i: int| spec_pad(target@, i));

    let mut records: Vec<Record> = Vec::new();
    let mut cursor: u128 = 0;

    proof {
        assert(spec_records(records@) =~= Seq::empty());
        assert(spec_encode_records(spec_records(records@)) =~= Seq::empty());
        assert(spec_apply_records(init_fwd, 0, spec_records(records@)) =~= init_fwd);
        assert(spec_apply_records(init_rev, 0, spec_records(records@)) =~= init_rev);
    }

    while cursor < max_size_u128
        invariant_except_break
            cursor as nat == spec_records_end_pos(spec_records(records@), 0),
            forall|i: int|
                0 <= i < target@.len() ==> (#[trigger] spec_apply_records(
                    init_fwd,
                    0,
                    spec_records(records@),
                )[i]) == if i < cursor {
                    target@[i]
                } else {
                    spec_pad(source@, i)
                },
            forall|i: int|
                0 <= i < source@.len() ==> (#[trigger] spec_apply_records(
                    init_rev,
                    0,
                    spec_records(records@),
                )[i]) == if i < cursor {
                    source@[i]
                } else {
                    spec_pad(target@, i)
                },
        invariant
            max_size == spec_max_size(source@.len(), target@.len()),
            max_size_u128 as nat == max_size as nat,
            max_size <= MAX_VLV,
            cursor <= max_size_u128 + 1,
            spec_records_well_formed(spec_records(records@), 0, max_size as nat),
            spec_records(records@).all(|r: SpecRecord| r.xor_bytes.len() > 0),
            spec_encode_records(spec_records(records@)).len() <= 2 * (cursor as nat),
            spec_apply_records(init_fwd, 0, spec_records(records@)).len() == target@.len(),
            spec_apply_records(init_rev, 0, spec_records(records@)).len() == source@.len(),
        ensures
            spec_apply_records(init_fwd, 0, spec_records(records@)) =~= target@,
            spec_apply_records(init_rev, 0, spec_records(records@)) =~= source@,
        decreases (max_size_u128 + 1) - cursor,
    {
        #[expect(
            clippy::as_conversions,
            reason = "Verus proves cursor < max_size <= usize::MAX"
        )]
        let start_from = cursor as usize;
        let Some((record, end)) = next_diff_record(source, target, max_size, start_from) else {
            proof {
                lemma_diff_finish(
                    source@,
                    target@,
                    init_fwd,
                    init_rev,
                    spec_records(records@),
                    cursor as nat,
                    max_size as nat,
                );
            }
            break;
        };

        let ghost old_records = spec_records(records@);
        let ghost spec_r = record.spec_view();
        records.push(record);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves end <= max_size <= u64::MAX so +1 fits in u128"
        )]
        let next_cursor = usize_to_u128(end) + 1;

        proof {
            lemma_diff_step(
                source@,
                target@,
                init_fwd,
                init_rev,
                old_records,
                spec_records(records@),
                spec_r,
                cursor as nat,
                end as nat,
                max_size as nat,
            );
        }

        cursor = next_cursor;
    }

    records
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

    let records = build_diff_records(source, target);
    let source_crc32 = crc32(source);
    let target_crc32 = crc32(target);
    let patch = Patch::new(source_size, target_size, records, source_crc32, target_crc32);

    proof {
        lemma_encode_vlv_len_bounds(source_size as nat);
        lemma_encode_vlv_len_bounds(target_size as nat);
        assert(spec_encode(patch@).len() <= spec_create_size_bound(source@, target@));
        assert(spec_apply(source@, patch@) == Some(target@));
        assert(spec_apply(target@, patch@) == Some(source@));
    }

    encode(&patch)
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
    while output.len() < output_size
        invariant
            copy_len <= output@.len() <= output_size,
            copy_len <= input@.len(),
            copy_len == if input@.len() < output_size {
                input@.len()
            } else {
                output_size as nat
            },
            forall|i: int| 0 <= i < output@.len() ==> output@[i] == spec_pad(input@, i),
        decreases output_size - output@.len(),
    {
        output.push(0);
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
        forall|i: int| cursor <= i < cursor + spec_r.skip ==> spec_pad(source, i) == spec_pad(target, i),
        end < max_size ==> spec_pad(source, end as int) == spec_pad(target, end as int),
        forall|k: int|
            0 <= k < spec_r.xor_bytes.len() ==> {
                &&& spec_r.xor_bytes[k] == (spec_pad(source, cursor + spec_r.skip + k) ^ spec_pad(
                    target,
                    cursor + spec_r.skip + k,
                ))
                &&& spec_r.xor_bytes[k] != 0_u8
            },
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
    assert(spec_r.xor_bytes.all(|b: u8| b != 0_u8));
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

proof fn lemma_xor_nonzero(lhs: u8, rhs: u8)
    requires
        lhs != rhs,
    ensures
        (lhs ^ rhs) != 0_u8,
{
    assert(lhs != rhs ==> (lhs ^ rhs) != 0_u8) by (bit_vector);
}

fn next_diff_record(
    source: &[u8],
    target: &[u8],
    max_size: usize,
    cursor: usize,
) -> (found: Option<(Record, usize)>)
    requires
        max_size == spec_max_size(source@.len(), target@.len()),
        max_size <= MAX_VLV,
        cursor < max_size,
    ensures
        match found {
            None => forall|i: int|
                (cursor as int) <= i < max_size ==> spec_pad(source@, i) == spec_pad(target@, i),
            Some((record, end)) => {
                let start = (cursor as nat) + record.spec_view().skip;
                &&& (cursor as nat) <= start < (end as nat) <= (max_size as nat)
                &&& record.spec_view().xor_bytes.len() == (end as nat) - start
                &&& forall|i: int|
                    (cursor as int) <= i < start ==> spec_pad(source@, i) == spec_pad(target@, i)
                &&& end < max_size ==> spec_pad(source@, end as int) == spec_pad(
                    target@,
                    end as int,
                )
                &&& forall|k: int|
                    0 <= k < record.spec_view().xor_bytes.len() ==> {
                        &&& record.spec_view().xor_bytes[k] == (spec_pad(source@, start + k)
                            ^ spec_pad(target@, start + k))
                        &&& record.spec_view().xor_bytes[k] != 0_u8
                    }
            }
        },
{
    let mut start = cursor;
    while start < max_size && pad_byte(source, start) == pad_byte(target, start)
        invariant
            cursor <= start <= max_size,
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

    if start == max_size {
        return None;
    }

    #[expect(
        clippy::arithmetic_side_effects,
        clippy::as_conversions,
        reason = "Verus proves cursor <= start < max_size <= u64::MAX"
    )]
    let skip = (start - cursor) as u64;

    let mut xor_bytes: Vec<u8> = Vec::new();
    let mut end = start;
    while end < max_size && pad_byte(source, end) != pad_byte(target, end)
        invariant
            start <= end <= max_size,
            xor_bytes@.len() == end - start,
            forall|k: int|
                0 <= k < xor_bytes@.len() ==> {
                    &&& xor_bytes@[k] == (spec_pad(source@, start + k) ^ spec_pad(
                        target@,
                        start + k,
                    ))
                    &&& xor_bytes@[k] != 0_u8
                },
        decreases max_size - end,
    {
        let diff = pad_byte(source, end) ^ pad_byte(target, end);
        proof {
            lemma_xor_nonzero(spec_pad(source@, end as int), spec_pad(target@, end as int));
        }
        xor_bytes.push(diff);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves end < max_size <= usize::MAX"
        )]
        {
            end += 1;
        }
    }

    Some((Record::new(skip, xor_bytes), end))
}

const fn pad_byte(bytes: &[u8], idx: usize) -> (byte: u8)
    ensures
        byte == spec_pad(bytes@, idx as int),
{
    if idx < bytes.len() {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < bytes.len()"
        )]
        bytes[idx]
    } else {
        0
    }
}

}
