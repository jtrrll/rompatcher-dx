use std::num::NonZeroU16;

use vstd::prelude::*;
use vstd::slice::slice_to_vec;
#[cfg(verus_only)]
use vstd::std_specs::convert::TryFromSpecImpl;

#[cfg(verus_only)]
use super::model::spec_records;
use super::model::{Offset, Payload, Record};
#[cfg(verus_only)]
use super::spec::{
    SpecPatch, SpecRecord, spec_encode, spec_encode_record, spec_encode_records, spec_encode_u16,
    spec_encode_u24,
};
use super::{
    EOF_MARKER, EOF_OFFSET, MAGIC_HEADER, Patch, PatchError, REGULAR_HEADER_LEN, RLE_RECORD_LEN,
};
#[cfg(verus_only)]
use super::{MAX_OFFSET, MAX_RECORD_LEN};

verus! {

const TRUNCATE_LEN: usize = 3;

#[cfg(verus_only)]
impl TryFromSpecImpl<&[u8]> for Patch {
    open spec fn obeys_try_from_spec() -> bool {
        false
    }

    open spec fn try_from_spec(_raw: &[u8]) -> Result<Self, PatchError> {
        arbitrary()
    }
}

#[cfg(verus_only)]
impl TryFromSpecImpl<&Patch> for Vec<u8> {
    open spec fn obeys_try_from_spec() -> bool {
        false
    }

    open spec fn try_from_spec(_patch: &Patch) -> Result<Self, PatchError> {
        arbitrary()
    }
}

#[cfg(verus_only)]
impl TryFromSpecImpl<Patch> for Vec<u8> {
    open spec fn obeys_try_from_spec() -> bool {
        false
    }

    open spec fn try_from_spec(_patch: Patch) -> Result<Self, PatchError> {
        arbitrary()
    }
}

impl TryFrom<&[u8]> for Patch {
    type Error = PatchError;

    fn try_from(raw: &[u8]) -> (result: Result<Self, Self::Error>)
        ensures
            match result {
                Ok(patch) => {
                    &&& patch@.well_formed()
                    &&& spec_encode(patch@) =~= raw@
                    &&& forall|other: SpecPatch|
                        #[trigger] other.well_formed() && spec_encode(other) =~= raw@
                            ==> other == patch@
                }
                Err(_) => forall|patch: SpecPatch|
                    #[trigger] patch.well_formed() ==> spec_encode(patch) != raw@,
            },
    {
        decode(raw)
    }
}

impl TryFrom<&Patch> for Vec<u8> {
    type Error = PatchError;

    fn try_from(patch: &Patch) -> (result: Result<Self, Self::Error>)
        ensures
            match result {
                Ok(bytes) => bytes@ =~= spec_encode(patch@),
                Err(_) => spec_encode(patch@).len() > isize::MAX,
            },
    {
        encode(patch)
    }
}

impl TryFrom<Patch> for Vec<u8> {
    type Error = PatchError;

    fn try_from(patch: Patch) -> (result: Result<Self, Self::Error>)
        ensures
            match result {
                Ok(bytes) => bytes@ =~= spec_encode(patch@),
                Err(_) => spec_encode(patch@).len() > isize::MAX,
            },
    {
        encode(&patch)
    }
}

/// Encodes a well-formed IPS patch to bytes.
///
/// # Errors
///
/// Returns [`PatchError::CapacityExceeded`] if the encoded byte length exceeds platform capacity.
pub fn encode(patch: &Patch) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(bytes) => bytes@ =~= spec_encode(patch@),
            Err(_) => spec_encode(patch@).len() > isize::MAX,
        },
{
    let Some(total_len) = encoded_len(patch) else {
        return Err(PatchError::CapacityExceeded);
    };
    let mut output: Vec<u8> = Vec::with_capacity(total_len);
    output.extend_from_slice(&MAGIC_HEADER);

    let records = patch.records();
    for record in it: records
        invariant
            spec_records(records@) == patch@.records,
            output@ =~= MAGIC_HEADER@ + spec_encode_records(patch@.records.take(it.index())),
    {
        broadcast use lemma_encode_records_take_step;

        encode_record(record, &mut output);
    }

    output.extend_from_slice(&EOF_MARKER);
    if let Some(truncate) = patch.truncate() {
        push_offset(truncate, &mut output);
    }

    proof {
        assert(patch@.records.take(records.len() as int) =~= patch@.records);
    }
    Ok(output)
}

/// Decodes an IPS patch from raw bytes.
///
/// # Errors
///
/// Returns a [`PatchError`] if `raw` is not a valid IPS patch.
pub fn decode(raw: &[u8]) -> (result: Result<Patch, PatchError>)
    ensures
        match result {
            Ok(patch) => {
                &&& patch@.well_formed()
                &&& spec_encode(patch@) =~= raw@
                &&& forall|other: SpecPatch|
                    #[trigger] other.well_formed() && spec_encode(other) =~= raw@
                        ==> other == patch@
            }
            Err(_) => forall|patch: SpecPatch|
                #[trigger] patch.well_formed() ==> spec_encode(patch) != raw@,
        },
{
    if !raw.starts_with(&MAGIC_HEADER) {
        proof {
            lemma_bad_header_no_patch(raw@);
        }
        return Err(PatchError::InvalidHeader);
    }

    let mut pos: usize = MAGIC_HEADER.len();
    let mut records: Vec<Record> = Vec::new();
    proof {
        lemma_decode_init(raw@);
    }

    loop
        invariant
            MAGIC_HEADER.len() <= pos <= raw@.len(),
            raw@.take(pos as int) =~= MAGIC_HEADER@ + spec_encode_records(spec_records(records@)),
            (exists|patch: SpecPatch| #[trigger] patch.well_formed() && spec_encode(patch) =~= raw@)
                ==> spec_valid_tail(raw@.skip(pos as int)),
        decreases raw@.len() - pos,
    {
        let Ok((offset, after_offset)) = take_offset(raw, pos) else {
            proof {
                lemma_short_tail_invalid(raw@.skip(pos as int));
            }
            return Err(PatchError::UnexpectedEof { offset: pos });
        };

        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves after_offset <= raw.len()"
        )]
        let remaining = raw.len() - after_offset;

        if offset.get() == EOF_OFFSET && (remaining == 0 || remaining == TRUNCATE_LEN) {
            let truncate = match remaining {
                TRUNCATE_LEN => Some(take_offset(raw, after_offset)?.0),
                _ => None,
            };
            let patch = Patch::new(records, truncate);
            proof {
                lemma_finish_decode(raw@, pos as int, patch@);
            }
            return Ok(patch);
        }

        let (record, next_pos) = match decode_record(offset, raw, after_offset) {
            Ok(decoded) => decoded,
            Err(err) => {
                proof {
                    lemma_failed_record_implies_invalid_tail(
                        raw@.skip(pos as int),
                        offset.get() as nat,
                        remaining as nat,
                    );
                }
                return Err(err);
            }
        };

        proof {
            record.lemma_well_formed();
            lemma_decode_step(
                raw@,
                pos as int,
                next_pos as int,
                spec_records(records@),
                record.spec_view(),
            );
            assert(spec_records(records@.push(record)) =~= spec_records(records@).push(
                record.spec_view(),
            ));
        }
        records.push(record);
        pos = next_pos;
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "u16 quotient and remainder by 256 both fit in u8"
)]
fn push_u16(value: u16, output: &mut Vec<u8>)
    ensures
        final(output)@ =~= old(output)@ + spec_encode_u16(value as nat),
{
    output.push((value / 256) as u8);
    output.push((value % 256) as u8);
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "Verus proves offset <= MAX_OFFSET (0xFF_FFFF), so each big-endian byte fits in u8"
)]
fn push_offset(offset: Offset, output: &mut Vec<u8>)
    ensures
        final(output)@ =~= old(output)@ + spec_encode_u24(offset.get() as nat),
{
    let value = offset.get();
    output.push((value / 0x0001_0000) as u8);
    output.push(((value / 256) % 256) as u8);
    output.push((value % 256) as u8);
}

fn encode_record(record: &Record, output: &mut Vec<u8>)
    ensures
        final(output)@ =~= old(output)@ + spec_encode_record(record.spec_view()),
{
    match record {
        Record::Regular { offset, payload } => {
            push_offset(*offset, output);
            push_u16(payload.len().get(), output);
            output.extend_from_slice(payload.as_slice());
        }
        Record::RunLengthEncoded {
            offset,
            size,
            value,
        } => {
            push_offset(*offset, output);
            push_u16(0, output);
            push_u16(size.get(), output);
            output.push(*value);
        }
    }
}

fn encoded_len(patch: &Patch) -> (len: Option<usize>)
    ensures
        match len {
            Some(total) => total as nat == spec_encode(patch@).len() && total <= isize::MAX,
            None => spec_encode(patch@).len() > isize::MAX,
        },
{
    let trailer_len: usize = match patch.truncate() {
        Some(_) => TRUNCATE_LEN,
        None => 0,
    };
    let framing_len = MAGIC_HEADER
        .len()
        .checked_add(EOF_MARKER.len())?
        .checked_add(trailer_len)?;

    let records = patch.records();
    let mut total: usize = framing_len;

    for record in it: records
        invariant
            spec_records(records@) == patch@.records,
            framing_len as nat == MAGIC_HEADER@.len() + EOF_MARKER@.len() + match patch@.truncate {
                Some(_) => TRUNCATE_LEN as nat,
                None => 0nat,
            },
            total as nat == framing_len as nat + spec_encode_records(
                patch@.records.take(it.index()),
            ).len(),
    {
        broadcast use lemma_encode_records_take_step;

        let record_len = match record {
            Record::Regular { payload, .. } => {
                REGULAR_HEADER_LEN.checked_add(payload.as_slice().len())?
            }
            Record::RunLengthEncoded { .. } => RLE_RECORD_LEN,
        };
        let Some(next_total) = total.checked_add(record_len) else {
            proof {
                let prefix = patch@.records.take(it.index() + 1);
                let suffix = patch@.records.skip(it.index() + 1);
                assert(patch@.records =~= prefix + suffix);
                lemma_encode_records_concat(prefix, suffix);
            }
            return None;
        };
        total = next_total;
    }

    proof {
        assert(patch@.records.take(records.len() as int) =~= patch@.records);
    }
    if isize::try_from(total).is_err() {
        return None;
    }
    Some(total)
}

fn decode_record(offset: Offset, raw: &[u8], pos: usize) -> (result: Result<
    (Record, usize),
    PatchError,
>)
    requires
        3 <= pos <= raw@.len(),
        raw@.subrange((pos - 3) as int, pos as int) =~= spec_encode_u24(offset.get() as nat),
    ensures
        match result {
            Ok((record, next_pos)) => {
                &&& pos < next_pos <= raw@.len()
                &&& raw@.subrange((pos - 3) as int, next_pos as int) =~= spec_encode_record(
                    record.spec_view(),
                )
            }
            Err(_) => spec_no_record_prefix(raw@.skip((pos - 3) as int)),
        },
{
    let Ok((raw_size, after_size)) = take_u16(raw, pos) else {
        proof {
            lemma_no_record_prefix(raw@.skip((pos - 3) as int), 0);
        }
        return Err(PatchError::UnexpectedEof { offset: pos });
    };

    if raw_size != 0 {
        let len = usize::from(raw_size);
        let Ok((owned, next_pos)) = take_vec(raw, after_size, len) else {
            proof {
                lemma_no_record_prefix(raw@.skip((pos - 3) as int), raw_size as nat);
            }
            return Err(PatchError::UnexpectedEof { offset: after_size });
        };
        #[expect(
            clippy::unwrap_used,
            reason = "Verus proves 1 <= owned.len() <= MAX_RECORD_LEN"
        )]
        let payload = Payload::new(owned).unwrap();
        Ok((Record::Regular { offset, payload }, next_pos))
    } else {
        let Ok((raw_rle_size, after_rle_size)) = take_u16(raw, after_size) else {
            proof {
                lemma_no_record_prefix(raw@.skip((pos - 3) as int), 0);
            }
            return Err(PatchError::UnexpectedEof { offset: after_size });
        };
        let Ok((value, next_pos)) = take_u8(raw, after_rle_size) else {
            proof {
                lemma_no_record_prefix(raw@.skip((pos - 3) as int), 0);
            }
            return Err(PatchError::UnexpectedEof {
                offset: after_rle_size,
            });
        };
        let Some(size) = NonZeroU16::new(raw_rle_size) else {
            proof {
                lemma_no_record_prefix(raw@.skip((pos - 3) as int), 0);
            }
            #[expect(
                clippy::as_conversions,
                reason = "24-bit IPS offset fits in usize on >= 32-bit platforms"
            )]
            return Err(PatchError::ZeroRunLength {
                offset: offset.get() as usize,
            });
        };
        Ok((
            Record::RunLengthEncoded {
                offset,
                size,
                value,
            },
            next_pos,
        ))
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "Verus proves pos + 3 <= raw.len() and 24-bit value <= MAX_OFFSET"
)]
fn take_offset(raw: &[u8], pos: usize) -> (result: Result<(Offset, usize), PatchError>)
    requires
        pos <= raw@.len(),
    ensures
        match result {
            Ok((offset, next_pos)) => {
                &&& next_pos == pos + 3
                &&& next_pos <= raw@.len()
                &&& raw@.subrange(pos as int, next_pos as int) =~= spec_encode_u24(
                    offset.get() as nat,
                )
            }
            Err(_) => raw@.len() - pos < 3,
        },
{
    if raw.len() - pos < 3 {
        return Err(PatchError::UnexpectedEof { offset: pos });
    }
    let (high, mid, low) = (raw[pos], raw[pos + 1], raw[pos + 2]);
    let value = u32::from(high) * 0x0001_0000 + u32::from(mid) * 256 + u32::from(low);
    let offset = Offset::new(value).unwrap();
    proof {
        let v = value as nat;
        assert(v / 65536 == high as nat && (v / 256) % 256 == mid as nat && v % 256 == low as nat)
            by (nonlinear_arith)
            requires
                v == (high as nat) * 65536 + (mid as nat) * 256 + (low as nat),
                high < 256,
                mid < 256,
                low < 256,
        ;
        assert(spec_encode_u24(offset.get() as nat) =~= seq![high, mid, low]);
    }
    Ok((offset, pos + 3))
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves pos + 2 <= raw.len() and 16-bit arithmetic cannot overflow"
)]
fn take_u16(raw: &[u8], pos: usize) -> (result: Result<(u16, usize), PatchError>)
    requires
        pos <= raw@.len(),
    ensures
        match result {
            Ok((value, next_pos)) => {
                &&& next_pos == pos + 2
                &&& next_pos <= raw@.len()
                &&& raw@.subrange(pos as int, next_pos as int) =~= spec_encode_u16(value as nat)
            }
            Err(_) => raw@.len() - pos < 2,
        },
{
    if raw.len() - pos < 2 {
        return Err(PatchError::UnexpectedEof { offset: pos });
    }
    let value = u16::from(raw[pos]) * 256 + u16::from(raw[pos + 1]);
    Ok((value, pos + 2))
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves pos < raw.len()"
)]
const fn take_u8(raw: &[u8], pos: usize) -> (result: Result<(u8, usize), PatchError>)
    requires
        pos <= raw@.len(),
    ensures
        match result {
            Ok((value, next_pos)) => {
                &&& next_pos == pos + 1
                &&& next_pos <= raw@.len()
                &&& raw@.subrange(pos as int, next_pos as int) =~= seq![value]
            }
            Err(_) => raw@.len() - pos < 1,
        },
{
    if pos == raw.len() {
        return Err(PatchError::UnexpectedEof { offset: pos });
    }
    Ok((raw[pos], pos + 1))
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Verus proves pos + len <= raw.len()"
)]
fn take_vec(raw: &[u8], pos: usize, len: usize) -> (result: Result<(Vec<u8>, usize), PatchError>)
    requires
        pos <= raw@.len(),
    ensures
        match result {
            Ok((owned, next_pos)) => {
                &&& next_pos == pos + len
                &&& next_pos <= raw@.len()
                &&& owned@ =~= raw@.subrange(pos as int, next_pos as int)
            }
            Err(_) => raw@.len() - pos < len,
        },
{
    if raw.len() - pos < len {
        return Err(PatchError::UnexpectedEof { offset: pos });
    }
    let next_pos = pos + len;
    Ok((slice_to_vec(&raw[pos..next_pos]), next_pos))
}

spec fn spec_encode_tail(patch: SpecPatch) -> Seq<u8> {
    let trailer = match patch.truncate {
        Some(limit) => spec_encode_u24(limit),
        None => Seq::empty(),
    };
    spec_encode_records(patch.records) + EOF_MARKER@ + trailer
}

spec fn spec_valid_tail(tail: Seq<u8>) -> bool {
    exists|patch: SpecPatch| patch.well_formed() && #[trigger] spec_encode_tail(patch) =~= tail
}

spec fn spec_has_record_prefix(tail: Seq<u8>, rec: SpecRecord) -> bool {
    let enc = spec_encode_record(rec);
    enc.len() <= tail.len() && tail.take(enc.len() as int) =~= enc
}

spec fn spec_no_record_prefix(tail: Seq<u8>) -> bool {
    forall|rec: SpecRecord| #[trigger] rec.well_formed() ==> !spec_has_record_prefix(tail, rec)
}

broadcast proof fn lemma_encode_records_take_step(records: Seq<SpecRecord>, n: int)
    requires
        0 <= n < records.len(),
    ensures
        #[trigger] spec_encode_records(records.take(n + 1)) =~= spec_encode_records(
            records.take(n),
        ) + spec_encode_record(records[n]),
{
    let prefix = records.take(n + 1);
    assert(prefix.drop_last() =~= records.take(n));
    assert(prefix.last() == records[n]);
}

proof fn lemma_encode_records_concat(left: Seq<SpecRecord>, right: Seq<SpecRecord>)
    ensures
        spec_encode_records(left + right) =~= spec_encode_records(left) + spec_encode_records(
            right,
        ),
    decreases right.len(),
{
    if right.len() == 0 {
        assert(left + right =~= left);
    } else {
        let right_init = right.drop_last();
        assert((left + right).drop_last() =~= left + right_init);
        assert((left + right).last() == right.last());
        lemma_encode_records_concat(left, right_init);
    }
}

proof fn lemma_encode_u16_injective(a: nat, b: nat)
    requires
        a <= MAX_RECORD_LEN,
        b <= MAX_RECORD_LEN,
        spec_encode_u16(a) =~= spec_encode_u16(b),
    ensures
        a == b,
{
    assert(spec_encode_u16(a)[0] == spec_encode_u16(b)[0]);
    assert(spec_encode_u16(a)[1] == spec_encode_u16(b)[1]);
}

proof fn lemma_encode_u24_injective(a: nat, b: nat)
    requires
        a <= MAX_OFFSET,
        b <= MAX_OFFSET,
        spec_encode_u24(a) =~= spec_encode_u24(b),
    ensures
        a == b,
{
    assert(spec_encode_u24(a)[0] == spec_encode_u24(b)[0]);
    assert(spec_encode_u24(a)[1] == spec_encode_u24(b)[1]);
    assert(spec_encode_u24(a)[2] == spec_encode_u24(b)[2]);
}

proof fn lemma_match_record_size_bytes(rec: SpecRecord, raw_size: nat)
    requires
        rec.well_formed(),
        raw_size <= MAX_RECORD_LEN,
        spec_encode_record(rec).subrange(3, 5) =~= spec_encode_u16(raw_size),
    ensures
        raw_size > 0 ==> (rec is Regular && rec.len() == raw_size
            && spec_encode_record(rec).len() == 5 + raw_size),
        raw_size == 0 ==> (rec is RunLengthEncoded && spec_encode_record(rec).len() == 8),
{
    match rec {
        SpecRecord::Regular { payload, .. } => {
            assert(spec_encode_record(rec).subrange(3, 5) =~= spec_encode_u16(payload.len()));
            lemma_encode_u16_injective(payload.len(), raw_size);
        }
        SpecRecord::RunLengthEncoded { .. } => {
            assert(spec_encode_record(rec).subrange(3, 5) =~= spec_encode_u16(0));
            lemma_encode_u16_injective(0, raw_size);
        }
    }
}

proof fn lemma_no_record_prefix(tail: Seq<u8>, raw_size: nat)
    requires
        raw_size <= MAX_RECORD_LEN,
        tail.len() < 5
            || (tail.subrange(3, 5) =~= spec_encode_u16(raw_size) && (
                (raw_size > 0 && tail.len() - 5 < raw_size)
                || (raw_size == 0 && tail.len() < 8)
                || (raw_size == 0 && tail.len() >= 8 && tail.subrange(5, 7) =~= spec_encode_u16(0))
            )),
    ensures
        spec_no_record_prefix(tail),
{
    assert forall|rec: SpecRecord| #[trigger] rec.well_formed() implies !spec_has_record_prefix(
        tail,
        rec,
    ) by {
        let enc = spec_encode_record(rec);
        assert(enc.len() >= 6);
        if spec_has_record_prefix(tail, rec) {
            assert(enc.subrange(3, 5) =~= tail.subrange(3, 5));
            lemma_match_record_size_bytes(rec, raw_size);
            if let SpecRecord::RunLengthEncoded { size, .. } = rec {
                if tail.len() >= 8 {
                    assert(enc.subrange(5, 7) =~= spec_encode_u16(size));
                    assert(enc.subrange(5, 7) =~= tail.subrange(5, 7));
                    lemma_encode_u16_injective(size, 0);
                }
            }
        }
    };
}

proof fn lemma_encode_record_prefix_free(
    rec1: SpecRecord,
    rec2: SpecRecord,
    rest1: Seq<u8>,
    rest2: Seq<u8>,
)
    requires
        rec1.well_formed(),
        rec2.well_formed(),
        spec_encode_record(rec1) + rest1 =~= spec_encode_record(rec2) + rest2,
    ensures
        rec1 == rec2,
        rest1 =~= rest2,
{
    let enc1 = spec_encode_record(rec1);
    let enc2 = spec_encode_record(rec2);
    let full1 = enc1 + rest1;
    let full2 = enc2 + rest2;
    assert(enc1.subrange(0, 3) =~= spec_encode_u24(rec1.offset()));
    assert(enc2.subrange(0, 3) =~= spec_encode_u24(rec2.offset()));
    assert(enc1.subrange(0, 3) =~= full1.subrange(0, 3));
    assert(enc2.subrange(0, 3) =~= full2.subrange(0, 3));
    lemma_encode_u24_injective(rec1.offset(), rec2.offset());

    let tag1 = match rec1 {
        SpecRecord::Regular { payload, .. } => payload.len(),
        SpecRecord::RunLengthEncoded { .. } => 0nat,
    };
    assert(enc1.subrange(3, 5) =~= full1.subrange(3, 5));
    assert(enc2.subrange(3, 5) =~= full2.subrange(3, 5));
    lemma_match_record_size_bytes(rec2, tag1);

    match (rec1, rec2) {
        (SpecRecord::Regular { payload: p1, .. }, SpecRecord::Regular { payload: p2, .. }) => {
            assert(p1 =~= full1.subrange(5, enc1.len() as int));
            assert(p2 =~= full2.subrange(5, enc2.len() as int));
            assert(rest1 =~= full1.skip(enc1.len() as int));
            assert(rest2 =~= full2.skip(enc2.len() as int));
        }
        (
            SpecRecord::RunLengthEncoded { size: s1, value: v1, .. },
            SpecRecord::RunLengthEncoded { size: s2, value: v2, .. },
        ) => {
            assert(spec_encode_u16(s1) =~= full1.subrange(5, 7));
            assert(spec_encode_u16(s2) =~= full2.subrange(5, 7));
            lemma_encode_u16_injective(s1, s2);
            assert(v1 == full1[7] && v2 == full2[7]);
            assert(rest1 =~= full1.skip(8));
            assert(rest2 =~= full2.skip(8));
        }
        _ => {}
    }
}

proof fn lemma_bad_header_no_patch(raw: Seq<u8>)
    requires
        !(raw.len() >= 5 && raw.take(5) =~= MAGIC_HEADER@),
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch| #[trigger] patch.well_formed() implies spec_encode(patch)
        != raw by {
        if spec_encode(patch) =~= raw {
            assert(raw.len() >= 5 && raw.take(5) =~= MAGIC_HEADER@);
        }
    };
}

proof fn lemma_decode_init(raw: Seq<u8>)
    requires
        raw.len() >= 5,
        raw.take(5) =~= MAGIC_HEADER@,
    ensures
        raw.take(5) =~= MAGIC_HEADER@ + spec_encode_records(Seq::empty()),
        (exists|patch: SpecPatch| #[trigger] patch.well_formed() && spec_encode(patch) =~= raw)
            ==> spec_valid_tail(raw.skip(5)),
{
    if exists|patch: SpecPatch| #[trigger] patch.well_formed() && spec_encode(patch) =~= raw {
        let patch = choose|patch: SpecPatch| patch.well_formed() && spec_encode(patch) =~= raw;
        assert(spec_encode_tail(patch) =~= raw.skip(5));
    }
}

proof fn lemma_finish_decode(raw: Seq<u8>, pos: int, patch: SpecPatch)
    requires
        5 <= pos <= raw.len(),
        patch.well_formed(),
        raw.take(pos) =~= MAGIC_HEADER@ + spec_encode_records(patch.records),
        pos + 3 <= raw.len(),
        raw.subrange(pos, pos + 3) =~= spec_encode_u24(EOF_OFFSET as nat),
        match patch.truncate {
            Some(limit) => pos + 6 == raw.len() && raw.subrange(pos + 3, pos + 6)
                =~= spec_encode_u24(limit),
            None => pos + 3 == raw.len(),
        },
    ensures
        spec_encode(patch) =~= raw,
        forall|other: SpecPatch|
            #[trigger] other.well_formed() && spec_encode(other) =~= raw ==> other == patch,
{
    assert(spec_encode_u24(EOF_OFFSET as nat) =~= EOF_MARKER@);
    match patch.truncate {
        Some(limit) => {
            assert(raw =~= raw.take(pos) + raw.subrange(pos, pos + 3) + raw.subrange(pos + 3, pos + 6));
            assert(spec_encode(patch) =~= MAGIC_HEADER@ + spec_encode_records(patch.records)
                + EOF_MARKER@ + spec_encode_u24(limit));
        }
        None => {
            assert(raw =~= raw.take(pos) + raw.subrange(pos, pos + 3));
            assert(spec_encode(patch) =~= MAGIC_HEADER@ + spec_encode_records(patch.records)
                + EOF_MARKER@);
        }
    }
    assert(spec_encode(patch) =~= raw);
    assert forall|other: SpecPatch|
        #[trigger] other.well_formed() && spec_encode(other) =~= raw implies other == patch by {
        assert(spec_encode_tail(other) =~= spec_encode(other).skip(5));
        assert(spec_encode_tail(patch) =~= spec_encode(patch).skip(5));
        lemma_encode_tail_injective(other, patch);
    };
}

proof fn lemma_decode_step(
    raw: Seq<u8>,
    pos: int,
    next_pos: int,
    prev_records: Seq<SpecRecord>,
    record: SpecRecord,
)
    requires
        5 <= pos < next_pos <= raw.len(),
        record.well_formed(),
        raw.take(pos) =~= MAGIC_HEADER@ + spec_encode_records(prev_records),
        raw.subrange(pos, next_pos) =~= spec_encode_record(record),
        !(
            spec_encode_record(record).take(3) =~= EOF_MARKER@
                && (raw.len() - pos == 3 || raw.len() - pos == 6)
        ),
    ensures
        raw.take(next_pos) =~= MAGIC_HEADER@ + spec_encode_records(prev_records.push(record)),
        spec_valid_tail(raw.skip(pos)) ==> spec_valid_tail(raw.skip(next_pos)),
{
    let next_records = prev_records.push(record);
    assert(next_records.drop_last() =~= prev_records);
    assert(next_records.last() == record);
    assert(raw.take(next_pos) =~= raw.take(pos) + raw.subrange(pos, next_pos));

    let tail = raw.skip(pos);
    let step_len = (next_pos - pos) as nat;
    assert(tail.take(step_len as int) =~= raw.subrange(pos, next_pos));
    assert(tail.skip(step_len as int) =~= raw.skip(next_pos));
    if spec_valid_tail(tail) {
        let patch = choose|patch: SpecPatch| patch.well_formed() && spec_encode_tail(patch) =~= tail;
        if patch.records.len() == 0 {
            assert(tail.len() == 3 || tail.len() == 6);
            assert(spec_encode_record(record).len() >= 6);
            assert(tail.take(3) =~= EOF_MARKER@);
            assert(spec_encode_record(record).take(3) =~= EOF_MARKER@);
        } else {
            let rest_patch = SpecPatch {
                records: patch.records.skip(1),
                truncate: patch.truncate,
            };
            lemma_encode_tail_head(patch);
            assert(spec_encode_record(record) + tail.skip(step_len as int) =~= tail);
            lemma_encode_record_prefix_free(
                record,
                patch.records[0],
                tail.skip(step_len as int),
                spec_encode_tail(rest_patch),
            );
            assert(rest_patch.well_formed()) by {
                assert forall|i: int|
                    0 <= i < rest_patch.records.len() implies (#[trigger] rest_patch.records[i]).well_formed() by {
                    assert(rest_patch.records[i] == patch.records[i + 1]);
                };
            };
            assert(spec_encode_tail(rest_patch) =~= raw.skip(next_pos));
        }
    }
}

proof fn lemma_short_tail_invalid(tail: Seq<u8>)
    requires
        tail.len() < 3,
    ensures
        !spec_valid_tail(tail),
{
    if spec_valid_tail(tail) {
        let patch = choose|patch: SpecPatch| patch.well_formed() && spec_encode_tail(patch) =~= tail;
        assert(spec_encode_tail(patch).len() >= 3);
    }
}

proof fn lemma_failed_record_implies_invalid_tail(tail: Seq<u8>, offset: nat, remaining: nat)
    requires
        tail.len() == 3 + remaining,
        offset <= MAX_OFFSET,
        tail.take(3) =~= spec_encode_u24(offset),
        !(offset == EOF_OFFSET && (remaining == 0 || remaining == TRUNCATE_LEN)),
        spec_no_record_prefix(tail),
    ensures
        !spec_valid_tail(tail),
{
    if spec_valid_tail(tail) {
        let patch = choose|patch: SpecPatch| patch.well_formed() && spec_encode_tail(patch) =~= tail;
        if patch.records.len() == 0 {
            assert(spec_encode_u24(EOF_OFFSET as nat) =~= EOF_MARKER@);
            assert(tail.take(3) =~= EOF_MARKER@);
            lemma_encode_u24_injective(offset, EOF_OFFSET as nat);
        } else {
            lemma_encode_tail_head(patch);
            assert(spec_has_record_prefix(tail, patch.records[0]));
        }
    }
}

proof fn lemma_encode_tail_head(patch: SpecPatch)
    requires
        patch.well_formed(),
        patch.records.len() > 0,
    ensures
        spec_encode_tail(patch) =~= spec_encode_record(patch.records[0]) + spec_encode_tail(
            SpecPatch {
                records: patch.records.skip(1),
                truncate: patch.truncate,
            },
        ),
        spec_encode_tail(patch).len() >= 9,
        (SpecPatch { records: patch.records.skip(1), truncate: patch.truncate }).well_formed(),
{
    broadcast use lemma_encode_records_take_step;

    let head = patch.records.take(1);
    let rest_records = patch.records.skip(1);
    assert(patch.records =~= head + rest_records);
    lemma_encode_records_concat(head, rest_records);
    assert(spec_encode_records(patch.records.take(0)) =~= Seq::empty());
    assert(spec_encode_record(patch.records[0]).len() >= 6);
    assert(rest_records.all(|r: SpecRecord| r.well_formed())) by {
        assert forall|i: int| 0 <= i < rest_records.len() implies (#[trigger] rest_records[i])
            .well_formed() by {
            assert(rest_records[i] == patch.records[i + 1]);
        };
    };
}

proof fn lemma_encode_tail_injective(patch1: SpecPatch, patch2: SpecPatch)
    requires
        patch1.well_formed(),
        patch2.well_formed(),
        spec_encode_tail(patch1) =~= spec_encode_tail(patch2),
    ensures
        patch1 == patch2,
    decreases patch1.records.len(),
{
    let tail1 = spec_encode_tail(patch1);
    let tail2 = spec_encode_tail(patch2);
    if patch1.records.len() == 0 {
        assert(tail1.len() == 3 || tail1.len() == 6);
        if patch2.records.len() > 0 {
            lemma_encode_tail_head(patch2);
        }
        assert(patch1.records =~= patch2.records);
        if let (Some(a), Some(b)) = (patch1.truncate, patch2.truncate) {
            assert(spec_encode_u24(a) =~= tail1.skip(3));
            assert(spec_encode_u24(b) =~= tail2.skip(3));
            lemma_encode_u24_injective(a, b);
        }
    } else {
        lemma_encode_tail_head(patch1);
        if patch2.records.len() == 0 {
            assert(tail2.len() == 3 || tail2.len() == 6);
        }
        lemma_encode_tail_head(patch2);
        let rest1 = SpecPatch {
            records: patch1.records.skip(1),
            truncate: patch1.truncate,
        };
        let rest2 = SpecPatch {
            records: patch2.records.skip(1),
            truncate: patch2.truncate,
        };
        lemma_encode_record_prefix_free(
            patch1.records[0],
            patch2.records[0],
            spec_encode_tail(rest1),
            spec_encode_tail(rest2),
        );
        lemma_encode_tail_injective(rest1, rest2);
        assert(patch1.records =~= seq![patch1.records[0]] + rest1.records);
        assert(patch2.records =~= seq![patch2.records[0]] + rest2.records);
    }
}

}
