use vstd::prelude::*;
use vstd::slice::slice_to_vec;
#[cfg(verus_only)]
use vstd::std_specs::convert::TryFromSpecImpl;

use crate::crc32::crc32;
#[cfg(verus_only)]
use crate::crc32::spec_crc32;
use crate::vlv::{VlvError, decode_vlv, encode_vlv, vlv_encoded_len};
#[cfg(verus_only)]
use crate::vlv::{lemma_encode_vlv_len_bounds, lemma_encode_vlv_prefix_unique, spec_encode_vlv};

use super::error::PatchError;
use super::model::{Patch, Record};
#[cfg(verus_only)]
use super::model::{lemma_records_well_formed_push, spec_records, spec_records_end_pos};
#[cfg(verus_only)]
use super::spec::{
    SpecPatch, SpecRecord, spec_encode, spec_encode_record, spec_encode_records,
    spec_encode_u32_le, spec_encode_without_patch_crc, spec_max_size, spec_records_well_formed,
};
use super::{FOOTER_LEN, MAGIC_HEADER, MIN_PATCH_LEN};

verus! {

const CRC_LEN: usize = 4;

const HEADER_LEN: usize = 4;

const TERMINATOR_LEN: usize = 1;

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

#[derive(Clone, Copy)]
struct DecodeHeader {
    body_end: usize,
    max_size: u64,
    _pos_after_source: usize,
    pos_after_target: usize,
    _source_size: u64,
    _target_size: u64,
}

fn check_record_bounds(
    pos_rom: u128,
    skip: u64,
    xor_len: usize,
    max_size: u64,
) -> (next_pos_rom: Option<u128>)
    ensures
        match next_pos_rom {
            Some(next) => {
                &&& (pos_rom as nat) < (max_size as nat)
                &&& (skip as nat) < (max_size as nat) - (pos_rom as nat)
                &&& (xor_len as nat) <= (max_size as nat) - ((pos_rom as nat) + (skip as nat))
                &&& next as nat == (pos_rom as nat) + (skip as nat) + (xor_len as nat) + 1
            }
            None => !((pos_rom as nat) < (max_size as nat) && (skip as nat) < (max_size as nat) - (
            pos_rom as nat) && (xor_len as nat) <= (max_size as nat) - ((pos_rom as nat) + (
            skip as nat))),
        },
{
    let max_size_u128 = u128::from(max_size);
    let remaining_after_pos = max_size_u128.checked_sub(pos_rom)?;
    let skip_u128 = u128::from(skip);
    if remaining_after_pos == 0 || skip_u128 >= remaining_after_pos {
        return None;
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves pos_rom + skip_u128 < max_size_u128 <= u64::MAX"
    )]
    let start_rom = pos_rom + skip_u128;
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves start_rom < max_size_u128"
    )]
    let remaining_after_start = max_size_u128 - start_rom;
    let xor_len_u128 = usize_to_u128(xor_len);
    if xor_len_u128 > remaining_after_start {
        return None;
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves start_rom + xor_len_u128 <= max_size_u128 <= u64::MAX so +1 fits in u128"
    )]
    Some(start_rom + xor_len_u128 + 1)
}

/// Decodes a UPS patch from raw bytes.
///
/// # Errors
///
/// Returns a [`PatchError`] if the header, `patch_crc32`, variable-length integers,
/// record terminators, or record bounds are invalid.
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
    if raw.len() < MIN_PATCH_LEN {
        proof {
            lemma_reject_short(raw@);
        }
        return Err(PatchError::InvalidHeader);
    }

    if !has_magic_header(raw) {
        proof {
            lemma_reject_magic(raw@);
        }
        return Err(PatchError::InvalidHeader);
    }

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves raw.len() >= MIN_PATCH_LEN == 18 > FOOTER_LEN == 12 > CRC_LEN == 4"
    )]
    let (body_end, patch_crc_offset) = (raw.len() - FOOTER_LEN, raw.len() - CRC_LEN);

    let expected_patch_crc = read_u32_le(raw, patch_crc_offset);
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves patch_crc_offset <= raw.len()"
    )]
    let actual_patch_crc = crc32(&raw[..patch_crc_offset]);
    if actual_patch_crc != expected_patch_crc {
        proof {
            lemma_reject_patch_crc(raw@, patch_crc_offset, expected_patch_crc, actual_patch_crc);
        }
        return Err(PatchError::PatchChecksumMismatch {
            expected: expected_patch_crc,
            actual: actual_patch_crc,
        });
    }

    let (source_size, pos_after_source) = match decode_vlv(raw, HEADER_LEN, body_end) {
        Ok(decoded) => decoded,
        Err(err) => {
            proof {
                lemma_reject_source_vlv(raw@, body_end);
            }
            return Err(map_vlv_error(err, HEADER_LEN));
        }
    };

    let (target_size, pos_after_target) = match decode_vlv(raw, pos_after_source, body_end) {
        Ok(decoded) => decoded,
        Err(err) => {
            proof {
                lemma_reject_target_vlv(raw@, pos_after_source, body_end, source_size);
            }
            return Err(map_vlv_error(err, pos_after_source));
        }
    };

    let max_size = if source_size >= target_size {
        source_size
    } else {
        target_size
    };
    let header = DecodeHeader {
        body_end,
        max_size,
        _pos_after_source: pos_after_source,
        pos_after_target,
        _source_size: source_size,
        _target_size: target_size,
    };
    let records = decode_records(raw, header)?;

    let source_crc32 = read_u32_le(raw, body_end);
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves body_end + CRC_LEN == raw.len() - 8 < raw.len()"
    )]
    let target_crc_offset = body_end + CRC_LEN;
    let target_crc32 = read_u32_le(raw, target_crc_offset);

    let patch = Patch::new(source_size, target_size, records, source_crc32, target_crc32);
    proof {
        let body = spec_encode_without_patch_crc(patch@);
        assert(raw@.subrange(0, HEADER_LEN as int) =~= MAGIC_HEADER@);
        assert(body =~= raw@.subrange(0, patch_crc_offset as int));
        assert(spec_crc32(body) == expected_patch_crc);
        assert(spec_encode(patch@) =~= raw@);
        assert forall|other: SpecPatch|
            #[trigger] other.well_formed() && spec_encode(other) =~= raw@ implies other
            == patch@ by {
            lemma_encode_patch_unique(other, patch@);
        };
    }
    Ok(patch)
}

fn decode_next_record(
    raw: &[u8],
    header: DecodeHeader,
    pos_raw: usize,
    pos_rom: u128,
    _records: &[Record],
) -> (result: Result<(Record, usize, u128), PatchError>)
    requires
        HEADER_LEN < header._pos_after_source < header.pos_after_target <= pos_raw
            < header.body_end,
        header.body_end + FOOTER_LEN == raw@.len(),
        header.max_size as nat == spec_max_size(
            header._source_size as nat,
            header._target_size as nat,
        ),
        spec_records_well_formed(spec_records(_records@), 0, header.max_size as nat),
        pos_rom as nat == spec_records_end_pos(spec_records(_records@), 0),
        raw@.subrange(HEADER_LEN as int, header._pos_after_source as int) =~= spec_encode_vlv(
            header._source_size as nat,
        ),
        raw@.subrange(header._pos_after_source as int, header.pos_after_target as int)
            =~= spec_encode_vlv(header._target_size as nat),
        raw@.subrange(header.pos_after_target as int, pos_raw as int) =~= spec_encode_records(
            spec_records(_records@),
        ),
    ensures
        match result {
            Ok((record, next_pos_raw, next_pos_rom)) => {
                let spec_r = record.spec_view();
                &&& pos_raw < next_pos_raw <= header.body_end
                &&& raw@.subrange(pos_raw as int, next_pos_raw as int) =~= spec_encode_record(
                    spec_r,
                )
                &&& spec_r.xor_bytes.all(|byte: u8| byte != 0_u8)
                &&& (pos_rom as nat) < (header.max_size as nat)
                &&& spec_r.skip < (header.max_size as nat) - (pos_rom as nat)
                &&& spec_r.xor_bytes.len() <= (header.max_size as nat) - ((pos_rom as nat)
                    + spec_r.skip)
                &&& next_pos_rom as nat == (pos_rom as nat) + spec_r.skip + spec_r.xor_bytes.len()
                    + 1
            }
            Err(_) => forall|patch: SpecPatch|
                #[trigger] patch.well_formed() ==> spec_encode(patch) != raw@,
        },
{
    let (skip, xor_start) = match decode_vlv(raw, pos_raw, header.body_end) {
        Ok(decoded_vlv) => decoded_vlv,
        Err(err) => {
            proof {
                lemma_reject_record_vlv(
                    raw@,
                    header._pos_after_source,
                    header.pos_after_target,
                    pos_raw,
                    header.body_end,
                    header._source_size,
                    header._target_size,
                    pos_rom,
                    spec_records(_records@),
                );
            }
            return Err(map_vlv_error(err, pos_raw));
        }
    };

    let scan = scan_xor_end(raw, xor_start, header.body_end);
    if scan == header.body_end {
        proof {
            lemma_reject_unterminated_record(
                raw@,
                header._pos_after_source,
                header.pos_after_target,
                pos_raw,
                xor_start,
                header.body_end,
                header._source_size,
                header._target_size,
                pos_rom,
                skip,
                spec_records(_records@),
            );
        }
        return Err(PatchError::UnexpectedEof {
            offset: header.body_end,
        });
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves xor_start <= scan < body_end <= raw.len()"
    )]
    let xor_slice = &raw[xor_start..scan];
    let Some(next_pos_rom) = check_record_bounds(pos_rom, skip, xor_slice.len(), header.max_size)
    else {
        proof {
            lemma_reject_oob_record(
                raw@,
                header._pos_after_source,
                header.pos_after_target,
                header.body_end,
                pos_raw,
                xor_start,
                scan,
                pos_rom,
                header._source_size,
                header._target_size,
                skip,
                spec_records(_records@),
            );
        }
        return Err(PatchError::RecordOutOfBounds { offset: pos_raw });
    };

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves scan < body_end <= raw.len() <= usize::MAX"
    )]
    let next_pos_raw = scan + TERMINATOR_LEN;
    let record = Record::new(skip, slice_to_vec(xor_slice));
    proof {
        assert(raw@.subrange(pos_raw as int, next_pos_raw as int) =~= spec_encode_record(
            record.spec_view(),
        ));
    }
    Ok((record, next_pos_raw, next_pos_rom))
}

fn decode_records(raw: &[u8], header: DecodeHeader) -> (result: Result<Vec<Record>, PatchError>)
    requires
        HEADER_LEN < header._pos_after_source < header.pos_after_target <= header.body_end,
        header.body_end + FOOTER_LEN == raw@.len(),
        header.max_size as nat == spec_max_size(
            header._source_size as nat,
            header._target_size as nat,
        ),
        raw@.subrange(HEADER_LEN as int, header._pos_after_source as int) =~= spec_encode_vlv(
            header._source_size as nat,
        ),
        raw@.subrange(header._pos_after_source as int, header.pos_after_target as int)
            =~= spec_encode_vlv(header._target_size as nat),
    ensures
        match result {
            Ok(records) => {
                &&& spec_records_well_formed(spec_records(records@), 0, header.max_size as nat)
                &&& raw@.subrange(header.pos_after_target as int, header.body_end as int)
                    =~= spec_encode_records(spec_records(records@))
            }
            Err(_) => forall|patch: SpecPatch|
                #[trigger] patch.well_formed() ==> spec_encode(patch) != raw@,
        },
{
    let mut records: Vec<Record> = Vec::new();
    let mut pos_raw = header.pos_after_target;
    let mut pos_rom: u128 = 0;

    proof {
        assert(spec_records(records@) =~= Seq::empty());
        assert(spec_encode_records(spec_records(records@)) =~= Seq::empty());
    }

    while pos_raw < header.body_end
        invariant
            HEADER_LEN < header._pos_after_source < header.pos_after_target <= pos_raw
                <= header.body_end,
            header.body_end + FOOTER_LEN == raw@.len(),
            header.max_size as nat == spec_max_size(
                header._source_size as nat,
                header._target_size as nat,
            ),
            spec_records_well_formed(spec_records(records@), 0, header.max_size as nat),
            pos_rom as nat == spec_records_end_pos(spec_records(records@), 0),
            raw@.subrange(HEADER_LEN as int, header._pos_after_source as int) =~= spec_encode_vlv(
                header._source_size as nat,
            ),
            raw@.subrange(header._pos_after_source as int, header.pos_after_target as int)
                =~= spec_encode_vlv(header._target_size as nat),
            raw@.subrange(header.pos_after_target as int, pos_raw as int) =~= spec_encode_records(
                spec_records(records@),
            ),
        decreases header.body_end - pos_raw,
    {
        let (record, next_pos_raw, next_pos_rom) =
            decode_next_record(raw, header, pos_raw, pos_rom, records.as_slice())?;

        let ghost old_spec_records = spec_records(records@);
        let ghost spec_r = record.spec_view();
        records.push(record);

        proof {
            assert(spec_records(records@) =~= old_spec_records.push(spec_r));
            lemma_records_well_formed_push(old_spec_records, 0, header.max_size as nat, spec_r);
            assert(spec_records(records@).drop_last() =~= old_spec_records);
            assert(raw@.subrange(header.pos_after_target as int, next_pos_raw as int)
                =~= raw@.subrange(header.pos_after_target as int, pos_raw as int) + raw@.subrange(
                pos_raw as int,
                next_pos_raw as int,
            ));
        }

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
pub fn encode(patch: &Patch) -> (result: Result<Vec<u8>, PatchError>)
    ensures
        match result {
            Ok(bytes) => bytes@ =~= spec_encode(patch@),
            Err(_) => spec_encode(patch@).len() > isize::MAX,
        },
{
    proof {
        patch.lemma_well_formed();
    }
    let total_len = encoded_len(patch)?;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&MAGIC_HEADER);
    encode_vlv(patch.source_size(), &mut out);
    encode_vlv(patch.target_size(), &mut out);

    let records = patch.records();
    let ghost prefix = out@;
    let mut idx: usize = 0;
    while idx < records.len()
        invariant
            idx <= records@.len(),
            out@ =~= prefix + spec_encode_records(spec_records(records@).take(idx as int)),
        decreases records@.len() - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < records.len()"
        )]
        let record = &records[idx];
        encode_vlv(record.skip(), &mut out);
        out.extend_from_slice(record.xor_bytes());
        out.push(0);
        proof {
            let sr = spec_records(records@);
            assert(sr.take((idx + 1) as int).drop_last() =~= sr.take(idx as int));
            assert(sr[idx as int] == record.spec_view());
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < records.len() <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }

    push_u32_le(&mut out, patch.source_crc32());
    push_u32_le(&mut out, patch.target_crc32());
    let ghost body_out = out@;
    let patch_crc = crc32(&out);
    push_u32_le(&mut out, patch_crc);

    proof {
        assert(spec_records(records@).take(records@.len() as int) =~= patch@.records);
        let body = spec_encode_without_patch_crc(patch@);
        assert(body_out =~= body);
        assert(patch_crc == spec_crc32(body));
        assert(out@ =~= body + spec_encode_u32_le(spec_crc32(body)));
        assert(out@ =~= spec_encode(patch@));
    }
    Ok(out)
}

fn encoded_len(patch: &Patch) -> (result: Result<usize, PatchError>)
    ensures
        match result {
            Ok(len) => len == spec_encode(patch@).len() && len <= isize::MAX,
            Err(_) => spec_encode(patch@).len() > isize::MAX,
        },
{
    let source_vlv_len = vlv_encoded_len(patch.source_size());
    let target_vlv_len = vlv_encoded_len(patch.target_size());
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "Verus proves HEADER_LEN + source_vlv_len + target_vlv_len + FOOTER_LEN <= 36"
    )]
    let mut total: usize = HEADER_LEN + source_vlv_len + target_vlv_len + FOOTER_LEN;

    let records = patch.records();
    let mut idx: usize = 0;
    while idx < records.len()
        invariant
            idx <= records@.len(),
            spec_records(records@) == patch@.records,
            total == HEADER_LEN + spec_encode_vlv(patch@.source_size).len() + spec_encode_vlv(
                patch@.target_size,
            ).len() + spec_encode_records(spec_records(records@).take(idx as int)).len()
                + FOOTER_LEN,
            total <= isize::MAX,
        decreases records@.len() - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < records.len()"
        )]
        let record = &records[idx];
        let skip_len = vlv_encoded_len(record.skip());
        let xor_len = record.xor_bytes().len();
        proof {
            let sr = spec_records(records@);
            assert(sr.take((idx + 1) as int).drop_last() =~= sr.take(idx as int));
            assert(sr[idx as int] == record.spec_view());
            assert(spec_encode_record(sr[idx as int]).len() == (skip_len as nat) + (xor_len as nat)
                + (TERMINATOR_LEN as nat));
            assert(spec_encode_records(sr.take((idx + 1) as int)).len() == spec_encode_records(
                sr.take(idx as int),
            ).len() + spec_encode_record(sr[idx as int]).len());
            lemma_encode_records_split(sr, (idx + 1) as int);
            assert(spec_encode(patch@).len() == HEADER_LEN + spec_encode_vlv(
                patch@.source_size,
            ).len() + spec_encode_vlv(patch@.target_size).len() + spec_encode_records(sr).len()
                + FOOTER_LEN);
            assert(spec_encode(patch@).len() >= (total as nat) + (skip_len as nat) + (
                xor_len as nat
            ) + (TERMINATOR_LEN as nat));
        }
        let Some(after_skip) = total.checked_add(skip_len) else {
            return Err(PatchError::CapacityExceeded);
        };
        let Some(after_xor) = after_skip.checked_add(xor_len) else {
            return Err(PatchError::CapacityExceeded);
        };
        let Some(next_total) = after_xor.checked_add(TERMINATOR_LEN) else {
            return Err(PatchError::CapacityExceeded);
        };
        if next_total > isize_max_usize() {
            return Err(PatchError::CapacityExceeded);
        }
        total = next_total;
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < records.len() <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }

    proof {
        assert(spec_records(records@).take(records@.len() as int) =~= patch@.records);
    }
    Ok(total)
}

const fn has_magic_header(raw: &[u8]) -> (matches: bool)
    requires
        raw@.len() >= HEADER_LEN,
    ensures
        matches <==> (raw@[0] == MAGIC_HEADER[0] && raw@[1] == MAGIC_HEADER[1]
            && raw@[2] == MAGIC_HEADER[2] && raw@[3] == MAGIC_HEADER[3]),
{
    let mut idx: usize = 0;
    while idx < HEADER_LEN
        invariant
            idx <= HEADER_LEN <= raw@.len(),
            forall|i: int| 0 <= i < idx ==> raw@[i] == MAGIC_HEADER[i],
        decreases HEADER_LEN - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < HEADER_LEN <= raw.len()"
        )]
        if raw[idx] != MAGIC_HEADER[idx] {
            return false;
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < HEADER_LEN == 4"
        )]
        {
            idx += 1;
        }
    }
    true
}

#[expect(
    clippy::as_conversions,
    reason = "isize::MAX is always non-negative and fits in usize"
)]
const fn isize_max_usize() -> (max: usize)
    ensures
        max == isize::MAX,
{
    isize::MAX as usize
}

proof fn lemma_decode_prefix_match(
    raw: Seq<u8>,
    pos_after_source: usize,
    pos_after_target: usize,
    pos_raw: usize,
    body_end: usize,
    source_size: u64,
    target_size: u64,
    decoded: Seq<SpecRecord>,
    pos_rom: u128,
    patch: SpecPatch,
)
    requires
        HEADER_LEN < pos_after_source < pos_after_target <= pos_raw <= body_end,
        body_end + FOOTER_LEN == raw.len(),
        spec_records_well_formed(
            decoded,
            0,
            spec_max_size(source_size as nat, target_size as nat),
        ),
        pos_rom as nat == spec_records_end_pos(decoded, 0),
        raw.subrange(HEADER_LEN as int, pos_after_source as int) =~= spec_encode_vlv(
            source_size as nat,
        ),
        raw.subrange(pos_after_source as int, pos_after_target as int) =~= spec_encode_vlv(
            target_size as nat,
        ),
        raw.subrange(pos_after_target as int, pos_raw as int) =~= spec_encode_records(decoded),
        patch.well_formed(),
        spec_encode(patch) == raw,
    ensures
        patch.source_size == source_size as nat,
        patch.target_size == target_size as nat,
        patch.records.len() >= decoded.len(),
        patch.records.take(decoded.len() as int) =~= decoded,
        spec_encode_records(patch.records.skip(decoded.len() as int)) =~= raw.subrange(
            pos_raw as int,
            body_end as int,
        ),
        spec_records_well_formed(
            patch.records.skip(decoded.len() as int),
            pos_rom as nat,
            spec_max_size(source_size as nat, target_size as nat),
        ),
{
    lemma_encode_body_split(patch);
    let mid = raw.subrange(HEADER_LEN as int, body_end as int);
    assert(mid =~= spec_encode_vlv(source_size as nat) + raw.subrange(
        pos_after_source as int,
        body_end as int,
    ));
    assert(mid =~= spec_encode_vlv(patch.source_size) + (spec_encode_vlv(patch.target_size)
        + spec_encode_records(patch.records)));
    lemma_encode_vlv_prefix_unique(
        patch.source_size,
        spec_encode_vlv(patch.target_size) + spec_encode_records(patch.records),
        source_size as nat,
        raw.subrange(pos_after_source as int, body_end as int),
    );
    let after_source = raw.subrange(pos_after_source as int, body_end as int);
    assert(after_source =~= spec_encode_vlv(target_size as nat) + raw.subrange(
        pos_after_target as int,
        body_end as int,
    ));
    lemma_encode_vlv_prefix_unique(
        patch.target_size,
        spec_encode_records(patch.records),
        target_size as nat,
        raw.subrange(pos_after_target as int, body_end as int),
    );
    let max_size = spec_max_size(source_size as nat, target_size as nat);
    lemma_records_wf_all_nonzero(decoded, 0, max_size);
    lemma_records_wf_all_nonzero(patch.records, 0, max_size);
    assert(spec_encode_records(decoded) + raw.subrange(pos_raw as int, body_end as int)
        =~= spec_encode_records(patch.records));
    lemma_encode_records_prefix_match(
        decoded,
        raw.subrange(pos_raw as int, body_end as int),
        patch.records,
    );
    lemma_records_wf_split(patch.records, decoded.len() as int, 0, max_size);
}

proof fn lemma_encode_body_split(patch: SpecPatch)
    requires
        patch.well_formed(),
    ensures
        spec_encode(patch).len() >= MIN_PATCH_LEN,
        spec_encode(patch).subrange(HEADER_LEN as int, (spec_encode(patch).len() - FOOTER_LEN) as int)
            =~= spec_encode_vlv(patch.source_size) + spec_encode_vlv(patch.target_size)
            + spec_encode_records(patch.records),
{
    lemma_encode_min_len(patch);
}

proof fn lemma_encode_min_len(patch: SpecPatch)
    requires
        patch.well_formed(),
    ensures
        spec_encode(patch).len() >= MIN_PATCH_LEN,
{
    lemma_encode_vlv_len_bounds(patch.source_size);
    lemma_encode_vlv_len_bounds(patch.target_size);
}

proof fn lemma_encode_patch_unique(a: SpecPatch, b: SpecPatch)
    requires
        a.well_formed(),
        b.well_formed(),
        spec_encode(a) =~= spec_encode(b),
    ensures
        a == b,
{
    lemma_encode_body_split(a);
    lemma_encode_body_split(b);
    let body_end = (spec_encode(a).len() - FOOTER_LEN) as int;
    let mid_a = spec_encode_vlv(a.source_size) + (spec_encode_vlv(a.target_size)
        + spec_encode_records(a.records));
    let mid_b = spec_encode_vlv(b.source_size) + (spec_encode_vlv(b.target_size)
        + spec_encode_records(b.records));
    assert(mid_a =~= spec_encode(a).subrange(HEADER_LEN as int, body_end));
    assert(mid_b =~= spec_encode(b).subrange(HEADER_LEN as int, body_end));
    assert(mid_a =~= mid_b);
    lemma_encode_vlv_prefix_unique(
        a.source_size,
        spec_encode_vlv(a.target_size) + spec_encode_records(a.records),
        b.source_size,
        spec_encode_vlv(b.target_size) + spec_encode_records(b.records),
    );
    lemma_encode_vlv_prefix_unique(
        a.target_size,
        spec_encode_records(a.records),
        b.target_size,
        spec_encode_records(b.records),
    );
    lemma_records_wf_all_nonzero(a.records, 0, a.max_size());
    lemma_records_wf_all_nonzero(b.records, 0, b.max_size());
    lemma_encode_records_unique(a.records, b.records);
    assert(spec_encode_u32_le(a.source_crc32) =~= spec_encode(a).subrange(body_end, body_end + 4));
    assert(spec_encode_u32_le(b.source_crc32) =~= spec_encode(b).subrange(body_end, body_end + 4));
    lemma_encode_u32_le_unique(a.source_crc32, b.source_crc32);
    assert(spec_encode_u32_le(a.target_crc32) =~= spec_encode(a).subrange(
        body_end + 4,
        body_end + 8,
    ));
    assert(spec_encode_u32_le(b.target_crc32) =~= spec_encode(b).subrange(
        body_end + 4,
        body_end + 8,
    ));
    lemma_encode_u32_le_unique(a.target_crc32, b.target_crc32);
}

proof fn lemma_encode_record_unique(
    a: SpecRecord,
    rest_a: Seq<u8>,
    b: SpecRecord,
    rest_b: Seq<u8>,
)
    requires
        a.xor_bytes.all(|byte: u8| byte != 0u8),
        b.xor_bytes.all(|byte: u8| byte != 0u8),
        spec_encode_record(a) + rest_a =~= spec_encode_record(b) + rest_b,
    ensures
        a == b,
        rest_a =~= rest_b,
{
    let after_a = a.xor_bytes + seq![0u8] + rest_a;
    let after_b = b.xor_bytes + seq![0u8] + rest_b;
    assert(spec_encode_vlv(a.skip) + after_a =~= spec_encode_record(a) + rest_a);
    assert(spec_encode_vlv(b.skip) + after_b =~= spec_encode_record(b) + rest_b);
    lemma_encode_vlv_prefix_unique(a.skip, after_a, b.skip, after_b);
    assert(a.xor_bytes.len() == b.xor_bytes.len()) by {
        if a.xor_bytes.len() < b.xor_bytes.len() {
            assert(after_a[a.xor_bytes.len() as int] == 0u8);
            assert(after_b[a.xor_bytes.len() as int] == b.xor_bytes[a.xor_bytes.len() as int]);
        } else if b.xor_bytes.len() < a.xor_bytes.len() {
            assert(after_b[b.xor_bytes.len() as int] == 0u8);
            assert(after_a[b.xor_bytes.len() as int] == a.xor_bytes[b.xor_bytes.len() as int]);
        }
    };
    assert(a.xor_bytes =~= b.xor_bytes) by {
        assert forall|i: int| 0 <= i < a.xor_bytes.len() implies a.xor_bytes[i] == b.xor_bytes[i] by {
            assert(after_a[i] == after_b[i]);
        };
    };
    assert(after_a.skip((a.xor_bytes.len() + 1) as int) =~= rest_a);
    assert(after_b.skip((b.xor_bytes.len() + 1) as int) =~= rest_b);
}

proof fn lemma_encode_records_cons(records: Seq<SpecRecord>)
    requires
        records.len() > 0,
    ensures
        spec_encode_records(records) =~= spec_encode_record(records[0]) + spec_encode_records(
            records.skip(1),
        ),
    decreases records.len(),
{
    if records.len() == 1 {
        assert(records.drop_last() =~= Seq::empty());
        assert(records.skip(1) =~= Seq::empty());
    } else {
        let prefix = records.drop_last();
        let last = records.last();
        lemma_encode_records_cons(prefix);
        assert(records.skip(1).drop_last() =~= prefix.skip(1));
        assert(records.skip(1).last() == last);
    }
}

proof fn lemma_encode_records_prefix_match(
    prefix: Seq<SpecRecord>,
    rest_bytes: Seq<u8>,
    full: Seq<SpecRecord>,
)
    requires
        prefix.all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0u8)),
        full.all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0u8)),
        spec_encode_records(prefix) + rest_bytes =~= spec_encode_records(full),
    ensures
        full.len() >= prefix.len(),
        full.take(prefix.len() as int) =~= prefix,
        spec_encode_records(full.skip(prefix.len() as int)) =~= rest_bytes,
    decreases prefix.len(),
{
    if prefix.len() == 0 {
        assert(full.take(0) =~= Seq::empty());
        assert(full.skip(0) =~= full);
    } else {
        lemma_encode_records_cons(prefix);
        assert(full.len() > 0) by {
            if full.len() == 0 {
                assert(spec_encode_record(prefix[0]).len() >= 1);
            }
        };
        lemma_encode_records_cons(full);
        assert(spec_encode_record(prefix[0]) + (spec_encode_records(prefix.skip(1)) + rest_bytes)
            =~= spec_encode_record(full[0]) + spec_encode_records(full.skip(1)));
        lemma_encode_record_unique(
            prefix[0],
            spec_encode_records(prefix.skip(1)) + rest_bytes,
            full[0],
            spec_encode_records(full.skip(1)),
        );
        lemma_encode_records_prefix_match(prefix.skip(1), rest_bytes, full.skip(1));
        assert(full.take(prefix.len() as int) =~= seq![full[0]] + full.skip(1).take(
            (prefix.len() - 1) as int,
        ));
        assert(prefix =~= seq![prefix[0]] + prefix.skip(1));
        assert(full.skip(prefix.len() as int) =~= full.skip(1).skip((prefix.len() - 1) as int));
    }
}

proof fn lemma_encode_records_split(records: Seq<SpecRecord>, k: int)
    requires
        0 <= k <= records.len(),
    ensures
        spec_encode_records(records) =~= spec_encode_records(records.take(k)) + spec_encode_records(
            records.skip(k),
        ),
    decreases records.len() - k,
{
    if k == records.len() {
        assert(records.take(k) =~= records);
        assert(records.skip(k) =~= Seq::empty());
    } else {
        let prefix = records.drop_last();
        lemma_encode_records_split(prefix, k);
        assert(prefix.take(k) =~= records.take(k));
        assert(records.skip(k).drop_last() =~= prefix.skip(k));
        assert(records.skip(k).last() == records.last());
    }
}

proof fn lemma_encode_records_unique(a: Seq<SpecRecord>, b: Seq<SpecRecord>)
    requires
        a.all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0_u8)),
        b.all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0_u8)),
        spec_encode_records(a) =~= spec_encode_records(b),
    ensures
        a =~= b,
    decreases a.len(),
{
    if a.len() == 0 {
        if b.len() > 0 {
            lemma_encode_records_cons(b);
            assert(spec_encode_record(b[0]).len() >= 1);
        }
    } else if b.len() == 0 {
        lemma_encode_records_cons(a);
        assert(spec_encode_record(a[0]).len() >= 1);
    } else {
        lemma_encode_records_cons(a);
        lemma_encode_records_cons(b);
        assert(a[0].xor_bytes.all(|byte: u8| byte != 0_u8));
        assert(b[0].xor_bytes.all(|byte: u8| byte != 0_u8));
        lemma_encode_record_unique(
            a[0],
            spec_encode_records(a.skip(1)),
            b[0],
            spec_encode_records(b.skip(1)),
        );
        assert(a.skip(1).all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0_u8))) by {
            assert forall|i: int| 0 <= i < a.skip(1).len() implies (#[trigger] a.skip(
                1,
            )[i]).xor_bytes.all(|byte: u8| byte != 0_u8) by {
                assert(a.skip(1)[i] == a[i + 1]);
            };
        };
        assert(b.skip(1).all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0_u8))) by {
            assert forall|i: int| 0 <= i < b.skip(1).len() implies (#[trigger] b.skip(
                1,
            )[i]).xor_bytes.all(|byte: u8| byte != 0_u8) by {
                assert(b.skip(1)[i] == b[i + 1]);
            };
        };
        lemma_encode_records_unique(a.skip(1), b.skip(1));
        assert(a =~= seq![a[0]] + a.skip(1));
        assert(b =~= seq![b[0]] + b.skip(1));
    }
}

proof fn lemma_encode_u32_le_unique(a: u32, b: u32)
    requires
        spec_encode_u32_le(a) =~= spec_encode_u32_le(b),
    ensures
        a == b,
{
    let ea = spec_encode_u32_le(a);
    let eb = spec_encode_u32_le(b);
    assert(ea[0] == eb[0] && ea[1] == eb[1] && ea[2] == eb[2] && ea[3] == eb[3]);
    assert(
        ((a & 0xFFu32) as u8) == ((b & 0xFFu32) as u8) && (((a >> 8u32) & 0xFFu32) as u8) == (
            ((b >> 8u32) & 0xFFu32) as u8
        ) && (((a >> 16u32) & 0xFFu32) as u8) == (((b >> 16u32) & 0xFFu32) as u8) && (
            ((a >> 24u32) & 0xFFu32) as u8
        ) == (((b >> 24u32) & 0xFFu32) as u8) ==> a == b
    ) by (bit_vector);
}

proof fn lemma_records_wf_all_nonzero(records: Seq<SpecRecord>, pos: nat, max_size: nat)
    requires
        spec_records_well_formed(records, pos, max_size),
    ensures
        records.all(|r: SpecRecord| r.xor_bytes.all(|byte: u8| byte != 0u8)),
    decreases records.len(),
{
    if records.len() > 0 {
        let r = records[0];
        lemma_records_wf_all_nonzero(
            records.skip(1),
            pos + r.skip + r.xor_bytes.len() + 1,
            max_size,
        );
        assert forall|i: int| 0 <= i < records.len() implies (#[trigger] records[i]).xor_bytes.all(
            |byte: u8| byte != 0u8,
        ) by {
            if i > 0 {
                assert(records[i] == records.skip(1)[i - 1]);
            }
        };
    }
}

proof fn lemma_records_wf_split(records: Seq<SpecRecord>, k: int, pos: nat, max_size: nat)
    requires
        0 <= k <= records.len(),
        spec_records_well_formed(records, pos, max_size),
    ensures
        spec_records_well_formed(
            records.skip(k),
            spec_records_end_pos(records.take(k), pos),
            max_size,
        ),
    decreases k,
{
    if k == 0 {
        assert(records.take(0) =~= Seq::empty());
        assert(records.skip(0) =~= records);
    } else {
        let r = records[0];
        let next_pos = pos + r.skip + r.xor_bytes.len() + 1;
        assert(records.take(k)[0] == r);
        assert(records.take(k).skip(1) =~= records.skip(1).take(k - 1));
        assert(records.skip(k) =~= records.skip(1).skip(k - 1));
        lemma_records_wf_split(records.skip(1), k - 1, next_pos, max_size);
    }
}

proof fn lemma_reject_magic(raw: Seq<u8>)
    requires
        raw.len() >= MIN_PATCH_LEN,
        raw[0] != MAGIC_HEADER[0] || raw[1] != MAGIC_HEADER[1] || raw[2] != MAGIC_HEADER[2]
            || raw[3] != MAGIC_HEADER[3],
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        let enc = spec_encode(patch);
        assert(enc.subrange(0, 4) =~= MAGIC_HEADER@);
        if enc == raw {
            assert(raw[0] == enc[0] && raw[1] == enc[1] && raw[2] == enc[2] && raw[3] == enc[3]);
        }
    };
}

proof fn lemma_reject_oob_record(
    raw: Seq<u8>,
    pos_after_source: usize,
    pos_after_target: usize,
    body_end: usize,
    pos_raw: usize,
    xor_start: usize,
    scan: usize,
    pos_rom: u128,
    source_size: u64,
    target_size: u64,
    skip: u64,
    decoded: Seq<SpecRecord>,
)
    requires
        HEADER_LEN < pos_after_source < pos_after_target <= pos_raw < xor_start <= scan < body_end,
        body_end + FOOTER_LEN == raw.len(),
        spec_records_well_formed(
            decoded,
            0,
            spec_max_size(source_size as nat, target_size as nat),
        ),
        pos_rom as nat == spec_records_end_pos(decoded, 0),
        raw.subrange(HEADER_LEN as int, pos_after_source as int) =~= spec_encode_vlv(
            source_size as nat,
        ),
        raw.subrange(pos_after_source as int, pos_after_target as int) =~= spec_encode_vlv(
            target_size as nat,
        ),
        raw.subrange(pos_after_target as int, pos_raw as int) =~= spec_encode_records(decoded),
        raw.subrange(pos_raw as int, xor_start as int) =~= spec_encode_vlv(skip as nat),
        forall|i: int| xor_start <= i < scan ==> raw[i] != 0u8,
        raw[scan as int] == 0u8,
        !((pos_rom as nat) < spec_max_size(source_size as nat, target_size as nat) && (skip as nat)
            < spec_max_size(source_size as nat, target_size as nat) - (pos_rom as nat) && (
            (scan - xor_start) as nat
        ) <= spec_max_size(source_size as nat, target_size as nat) - ((pos_rom as nat) + (
            skip as nat
        ))),
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            lemma_decode_prefix_match(
                raw,
                pos_after_source,
                pos_after_target,
                pos_raw,
                body_end,
                source_size,
                target_size,
                decoded,
                pos_rom,
                patch,
            );
            let rem = patch.records.skip(decoded.len() as int);
            assert(rem.len() > 0) by {
                if rem.len() == 0 {
                    assert(spec_encode_records(rem).len() == 0);
                }
            };
            lemma_encode_records_cons(rem);
            let next_r = rem[0];
            let cand = SpecRecord {
                skip: skip as nat,
                xor_bytes: raw.subrange(xor_start as int, scan as int),
            };
            assert(cand.xor_bytes.all(|b: u8| b != 0_u8)) by {
                assert forall|k: int| 0 <= k < cand.xor_bytes.len() implies cand.xor_bytes[k]
                    != 0_u8 by {
                    assert(cand.xor_bytes[k] == raw[xor_start + k]);
                };
            };
            assert(spec_encode_record(cand) =~= raw.subrange(pos_raw as int, (scan + 1) as int));
            assert(raw.subrange(pos_raw as int, body_end as int) =~= raw.subrange(
                pos_raw as int,
                (scan + 1) as int,
            ) + raw.subrange((scan + 1) as int, body_end as int));
            assert(spec_encode_record(next_r) + spec_encode_records(rem.skip(1)) =~= raw.subrange(
                pos_raw as int,
                body_end as int,
            ));
            lemma_encode_record_unique(
                next_r,
                spec_encode_records(rem.skip(1)),
                cand,
                raw.subrange((scan + 1) as int, body_end as int),
            );
            assert(next_r == cand);
            assert(spec_records_well_formed(rem, pos_rom as nat, patch.max_size()));
        }
    };
}

proof fn lemma_reject_patch_crc(
    raw: Seq<u8>,
    patch_crc_offset: usize,
    expected_patch_crc: u32,
    actual_patch_crc: u32,
)
    requires
        raw.len() >= MIN_PATCH_LEN,
        patch_crc_offset + CRC_LEN == raw.len(),
        spec_encode_u32_le(expected_patch_crc) =~= raw.subrange(
            patch_crc_offset as int,
            raw.len() as int,
        ),
        actual_patch_crc == spec_crc32(raw.subrange(0, patch_crc_offset as int)),
        actual_patch_crc != expected_patch_crc,
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            let body = spec_encode_without_patch_crc(patch);
            assert(body =~= raw.subrange(0, patch_crc_offset as int));
            assert(spec_encode_u32_le(spec_crc32(body)) =~= raw.subrange(
                patch_crc_offset as int,
                raw.len() as int,
            ));
            lemma_encode_u32_le_unique(spec_crc32(body), expected_patch_crc);
        }
    };
}

proof fn lemma_reject_record_vlv(
    raw: Seq<u8>,
    pos_after_source: usize,
    pos_after_target: usize,
    pos_raw: usize,
    body_end: usize,
    source_size: u64,
    target_size: u64,
    pos_rom: u128,
    decoded: Seq<SpecRecord>,
)
    requires
        HEADER_LEN < pos_after_source < pos_after_target <= pos_raw < body_end,
        body_end + FOOTER_LEN == raw.len(),
        spec_records_well_formed(
            decoded,
            0,
            spec_max_size(source_size as nat, target_size as nat),
        ),
        pos_rom as nat == spec_records_end_pos(decoded, 0),
        raw.subrange(HEADER_LEN as int, pos_after_source as int) =~= spec_encode_vlv(
            source_size as nat,
        ),
        raw.subrange(pos_after_source as int, pos_after_target as int) =~= spec_encode_vlv(
            target_size as nat,
        ),
        raw.subrange(pos_after_target as int, pos_raw as int) =~= spec_encode_records(decoded),
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                pos_raw as int,
                body_end as int,
            ),
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            lemma_decode_prefix_match(
                raw,
                pos_after_source,
                pos_after_target,
                pos_raw,
                body_end,
                source_size,
                target_size,
                decoded,
                pos_rom,
                patch,
            );
            let rem = patch.records.skip(decoded.len() as int);
            assert(rem.len() > 0) by {
                if rem.len() == 0 {
                    assert(spec_encode_records(rem).len() == 0);
                }
            };
            lemma_encode_records_cons(rem);
            let next_r = rem[0];
            let after_skip = next_r.xor_bytes + seq![0_u8] + spec_encode_records(rem.skip(1));
            assert(spec_encode_vlv(next_r.skip) + after_skip =~= raw.subrange(
                pos_raw as int,
                body_end as int,
            ));
            let skip_u64 = next_r.skip as u64;
            assert(spec_encode_vlv(skip_u64 as nat) + after_skip =~= raw.subrange(
                pos_raw as int,
                body_end as int,
            ));
        }
    };
}

proof fn lemma_reject_short(raw: Seq<u8>)
    requires
        raw.len() < MIN_PATCH_LEN,
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        lemma_encode_min_len(patch);
    };
}

proof fn lemma_reject_source_vlv(raw: Seq<u8>, body_end: usize)
    requires
        raw.len() >= MIN_PATCH_LEN,
        body_end + FOOTER_LEN == raw.len(),
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                HEADER_LEN as int,
                body_end as int,
            ),
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            lemma_encode_body_split(patch);
            let tail = spec_encode_vlv(patch.target_size) + spec_encode_records(patch.records);
            assert(spec_encode_vlv(patch.source_size) + tail =~= raw.subrange(
                HEADER_LEN as int,
                body_end as int,
            ));
            let ss: u64 = patch.source_size as u64;
            assert(spec_encode_vlv(ss as nat) + tail =~= raw.subrange(
                HEADER_LEN as int,
                body_end as int,
            ));
        }
    };
}

proof fn lemma_reject_target_vlv(
    raw: Seq<u8>,
    pos_after_source: usize,
    body_end: usize,
    source_size: u64,
)
    requires
        HEADER_LEN < pos_after_source <= body_end,
        body_end + FOOTER_LEN == raw.len(),
        raw.subrange(HEADER_LEN as int, pos_after_source as int) =~= spec_encode_vlv(
            source_size as nat,
        ),
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                pos_after_source as int,
                body_end as int,
            ),
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            lemma_encode_body_split(patch);
            let after_source = spec_encode_vlv(patch.target_size) + spec_encode_records(
                patch.records,
            );
            assert(spec_encode_vlv(patch.source_size) + after_source =~= raw.subrange(
                HEADER_LEN as int,
                body_end as int,
            ));
            assert(spec_encode_vlv(source_size as nat) + raw.subrange(
                pos_after_source as int,
                body_end as int,
            ) =~= raw.subrange(HEADER_LEN as int, body_end as int));
            lemma_encode_vlv_prefix_unique(
                patch.source_size,
                after_source,
                source_size as nat,
                raw.subrange(pos_after_source as int, body_end as int),
            );
            let ts: u64 = patch.target_size as u64;
            assert(spec_encode_vlv(ts as nat) + spec_encode_records(patch.records) =~= raw.subrange(
                pos_after_source as int,
                body_end as int,
            ));
        }
    };
}

proof fn lemma_reject_unterminated_record(
    raw: Seq<u8>,
    pos_after_source: usize,
    pos_after_target: usize,
    pos_raw: usize,
    xor_start: usize,
    body_end: usize,
    source_size: u64,
    target_size: u64,
    pos_rom: u128,
    skip: u64,
    decoded: Seq<SpecRecord>,
)
    requires
        HEADER_LEN < pos_after_source < pos_after_target <= pos_raw < xor_start <= body_end,
        body_end + FOOTER_LEN == raw.len(),
        spec_records_well_formed(
            decoded,
            0,
            spec_max_size(source_size as nat, target_size as nat),
        ),
        pos_rom as nat == spec_records_end_pos(decoded, 0),
        raw.subrange(HEADER_LEN as int, pos_after_source as int) =~= spec_encode_vlv(
            source_size as nat,
        ),
        raw.subrange(pos_after_source as int, pos_after_target as int) =~= spec_encode_vlv(
            target_size as nat,
        ),
        raw.subrange(pos_after_target as int, pos_raw as int) =~= spec_encode_records(decoded),
        raw.subrange(pos_raw as int, xor_start as int) =~= spec_encode_vlv(skip as nat),
        forall|i: int| xor_start <= i < body_end ==> raw[i] != 0_u8,
    ensures
        forall|patch: SpecPatch| #[trigger] patch.well_formed() ==> spec_encode(patch) != raw,
{
    assert forall|patch: SpecPatch|
        #[trigger] patch.well_formed() implies spec_encode(patch) != raw by {
        if spec_encode(patch) == raw {
            lemma_decode_prefix_match(
                raw,
                pos_after_source,
                pos_after_target,
                pos_raw,
                body_end,
                source_size,
                target_size,
                decoded,
                pos_rom,
                patch,
            );
            let rem = patch.records.skip(decoded.len() as int);
            assert(rem.len() > 0) by {
                if rem.len() == 0 {
                    assert(spec_encode_records(rem).len() == 0);
                }
            };
            lemma_encode_records_cons(rem);
            let next_r = rem[0];
            let after_skip = next_r.xor_bytes + seq![0_u8] + spec_encode_records(rem.skip(1));
            assert(spec_encode_vlv(next_r.skip) + after_skip =~= raw.subrange(
                pos_raw as int,
                body_end as int,
            ));
            assert(spec_encode_vlv(skip as nat) + raw.subrange(xor_start as int, body_end as int)
                =~= raw.subrange(pos_raw as int, body_end as int));
            lemma_encode_vlv_prefix_unique(
                next_r.skip,
                after_skip,
                skip as nat,
                raw.subrange(xor_start as int, body_end as int),
            );
            let zero_idx = xor_start + next_r.xor_bytes.len();
            assert(zero_idx < body_end);
            assert(after_skip[next_r.xor_bytes.len() as int] == 0_u8);
            assert(raw[zero_idx as int] == 0_u8);
        }
    };
}

const fn map_vlv_error(err: VlvError, offset: usize) -> PatchError {
    match err {
        VlvError::Overflow => PatchError::VarintOverflow { offset },
        VlvError::UnexpectedEof => PatchError::UnexpectedEof { offset },
    }
}

fn push_u32_le(out: &mut Vec<u8>, value: u32)
    ensures
        final(out)@ =~= old(out)@ + spec_encode_u32_le(value),
{
    #[expect(
        clippy::as_conversions,
        reason = "masked to 0xFF so each byte fits in u8"
    )]
    {
        out.push((value & 0xFF_u32) as u8);
        out.push(((value >> 8_u32) & 0xFF_u32) as u8);
        out.push(((value >> 16_u32) & 0xFF_u32) as u8);
        out.push(((value >> 24_u32) & 0xFF_u32) as u8);
    }
}

fn read_u32_le(raw: &[u8], offset: usize) -> (value: u32)
    requires
        offset + CRC_LEN <= raw@.len(),
    ensures
        spec_encode_u32_le(value) =~= raw@.subrange(offset as int, (offset + CRC_LEN) as int),
{
    #[expect(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Verus proves offset + 4 <= raw.len()"
    )]
    let (b0, b1, b2, b3) = (
        raw[offset],
        raw[offset + 1],
        raw[offset + 2],
        raw[offset + 3],
    );
    let value = u32::from(b0)
        | (u32::from(b1) << 8_u32)
        | (u32::from(b2) << 16_u32)
        | (u32::from(b3) << 24_u32);
    proof {
        assert(
            ((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((b3 as u32)
                << 24_u32)) & 0xFF_u32 == b0 as u32
        ) by (bit_vector);
        assert(
            (((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((b3 as u32)
                << 24_u32)) >> 8_u32) & 0xFF_u32 == b1 as u32
        ) by (bit_vector);
        assert(
            (((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((b3 as u32)
                << 24_u32)) >> 16_u32) & 0xFF_u32 == b2 as u32
        ) by (bit_vector);
        assert(
            (((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((b3 as u32)
                << 24_u32)) >> 24_u32) & 0xFF_u32 == b3 as u32
        ) by (bit_vector);
    }
    value
}

const fn scan_xor_end(raw: &[u8], xor_start: usize, body_end: usize) -> (scan: usize)
    requires
        xor_start <= body_end <= raw@.len(),
    ensures
        xor_start <= scan <= body_end,
        forall|i: int| xor_start <= i < scan ==> raw@[i] != 0_u8,
        scan < body_end ==> raw@[scan as int] == 0_u8,
{
    let mut scan = xor_start;
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves scan < body_end <= raw.len()"
    )]
    while scan < body_end && raw[scan] != 0
        invariant
            xor_start <= scan <= body_end <= raw@.len(),
            forall|i: int| xor_start <= i < scan ==> raw@[i] != 0_u8,
        decreases body_end - scan,
    {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves scan < body_end <= raw.len() <= usize::MAX"
        )]
        {
            scan += 1;
        }
    }
    scan
}

#[expect(
    clippy::as_conversions,
    reason = "usize widens losslessly to u128 on all Rust targets"
)]
const fn usize_to_u128(value: usize) -> (widened: u128)
    ensures
        widened as nat == value as nat,
{
    value as u128
}

}
