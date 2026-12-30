//! Trusted specification core for UPS.

#![expect(
    missing_debug_implementations,
    reason = "ghost spec types are never formatted at runtime"
)]
#![expect(missing_docs, reason = "Verus generates undocumented spec accessors")]

use vstd::prelude::*;

pub use crate::crc32::{spec_crc32, spec_crc32_bit, spec_crc32_byte, spec_crc32_update};
pub use crate::vlv::spec_encode_vlv;

use super::{MAGIC_HEADER, MAX_VLV};

verus! {

pub struct SpecRecord {
    pub skip: nat,
    pub xor_bytes: Seq<u8>,
}

pub struct SpecPatch {
    pub source_size: nat,
    pub target_size: nat,
    pub records: Seq<SpecRecord>,
    pub source_crc32: u32,
    pub target_crc32: u32,
}

impl SpecPatch {
    pub open spec fn max_size(self) -> nat {
        spec_max_size(self.source_size, self.target_size)
    }

    pub open spec fn well_formed(self) -> bool {
        &&& self.source_size <= MAX_VLV
        &&& self.target_size <= MAX_VLV
        &&& spec_records_well_formed(self.records, 0, self.max_size())
    }
}

pub open spec fn spec_max_size(source_size: nat, target_size: nat) -> nat {
    if source_size >= target_size {
        source_size
    } else {
        target_size
    }
}

pub open spec fn spec_records_well_formed(
    records: Seq<SpecRecord>,
    pos: nat,
    max_size: nat,
) -> bool
    decreases records.len(),
{
    if records.len() == 0 {
        true
    } else {
        let r = records[0];
        &&& r.xor_bytes.all(|b: u8| b != 0u8)
        &&& pos < max_size
        &&& r.skip < max_size - pos
        &&& r.xor_bytes.len() <= max_size - (pos + r.skip)
        &&& spec_records_well_formed(
            records.skip(1),
            pos + r.skip + r.xor_bytes.len() + 1,
            max_size,
        )
    }
}

pub open spec fn spec_encode_u32_le(value: u32) -> Seq<u8> {
    seq![
        (value & 0xFFu32) as u8,
        ((value >> 8u32) & 0xFFu32) as u8,
        ((value >> 16u32) & 0xFFu32) as u8,
        ((value >> 24u32) & 0xFFu32) as u8,
    ]
}

pub open spec fn spec_encode_record(record: SpecRecord) -> Seq<u8> {
    spec_encode_vlv(record.skip) + record.xor_bytes + seq![0u8]
}

pub open spec fn spec_encode_records(records: Seq<SpecRecord>) -> Seq<u8> {
    records.fold_left(
        Seq::empty(),
        |acc: Seq<u8>, record: SpecRecord| acc + spec_encode_record(record),
    )
}

pub open spec fn spec_encode_without_patch_crc(patch: SpecPatch) -> Seq<u8> {
    MAGIC_HEADER@ + spec_encode_vlv(patch.source_size) + spec_encode_vlv(patch.target_size)
        + spec_encode_records(patch.records) + spec_encode_u32_le(patch.source_crc32)
        + spec_encode_u32_le(patch.target_crc32)
}

pub open spec fn spec_encode(patch: SpecPatch) -> Seq<u8> {
    let body = spec_encode_without_patch_crc(patch);
    body + spec_encode_u32_le(spec_crc32(body))
}

pub open spec fn spec_pad(bytes: Seq<u8>, i: int) -> u8 {
    if 0 <= i < bytes.len() {
        bytes[i]
    } else {
        0u8
    }
}

pub open spec fn spec_apply_record(output: Seq<u8>, pos: nat, record: SpecRecord) -> Seq<u8> {
    let start = pos + record.skip;
    let end = start + record.xor_bytes.len();
    Seq::new(
        output.len(),
        |i: int|
            if start <= i < end {
                output[i] ^ record.xor_bytes[i - start]
            } else {
                output[i]
            },
    )
}

pub open spec fn spec_apply_records(
    output: Seq<u8>,
    pos: nat,
    records: Seq<SpecRecord>,
) -> Seq<u8>
    decreases records.len(),
{
    if records.len() == 0 {
        output
    } else {
        let r = records[0];
        let next_output = spec_apply_record(output, pos, r);
        let next_pos = pos + r.skip + r.xor_bytes.len() + 1;
        spec_apply_records(next_output, next_pos, records.skip(1))
    }
}

pub open spec fn spec_apply(input: Seq<u8>, patch: SpecPatch) -> Option<Seq<u8>> {
    let input_crc = spec_crc32(input);
    let direction: Option<(nat, u32)> =
        if input.len() == patch.source_size && input_crc == patch.source_crc32 {
            Some((patch.target_size, patch.target_crc32))
        } else if input.len() == patch.target_size && input_crc == patch.target_crc32 {
            Some((patch.source_size, patch.source_crc32))
        } else {
            None
        };
    match direction {
        None => None,
        Some((output_size, expected_crc)) => {
            let init = Seq::new(output_size, |i: int| spec_pad(input, i));
            let output = spec_apply_records(init, 0, patch.records);
            if spec_crc32(output) == expected_crc {
                Some(output)
            } else {
                None
            }
        }
    }
}

}
