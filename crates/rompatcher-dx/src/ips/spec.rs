//! Trusted specification core for IPS.

#![expect(
    missing_debug_implementations,
    reason = "ghost spec types are never formatted at runtime"
)]
#![expect(
    missing_docs,
    reason = "Verus generates undocumented enum accessor methods for SpecRecord"
)]

use vstd::math::{max, min};
use vstd::prelude::*;

use super::{EOF_MARKER, MAGIC_HEADER, MAX_OFFSET, MAX_RECORD_LEN};

verus! {

pub enum SpecRecord {
    Regular {
        offset: nat,
        payload: Seq<u8>,
    },
    RunLengthEncoded {
        offset: nat,
        size: nat,
        value: u8,
    },
}

impl SpecRecord {
    pub open spec fn offset(self) -> nat {
        match self {
            Self::Regular { offset, .. } | Self::RunLengthEncoded { offset, .. } => offset,
        }
    }

    pub open spec fn len(self) -> nat {
        match self {
            Self::Regular { payload, .. } => payload.len(),
            Self::RunLengthEncoded { size, .. } => size,
        }
    }

    pub open spec fn end(self) -> nat {
        self.offset() + self.len()
    }

    pub open spec fn well_formed(self) -> bool {
        &&& self.offset() <= MAX_OFFSET
        &&& 1 <= self.len() <= MAX_RECORD_LEN
    }
}

pub struct SpecPatch {
    pub records: Seq<SpecRecord>,
    pub truncate: Option<nat>,
}

impl SpecPatch {
    pub open spec fn well_formed(self) -> bool {
        &&& self.records.all(|r: SpecRecord| r.well_formed())
        &&& match self.truncate {
            Some(limit) => limit <= MAX_OFFSET,
            None => true,
        }
    }
}

pub open spec fn spec_encode_u16(value: nat) -> Seq<u8> {
    seq![((value / 256) % 256) as u8, (value % 256) as u8]
}

pub open spec fn spec_encode_u24(value: nat) -> Seq<u8> {
    seq![
        ((value / 65536) % 256) as u8,
        ((value / 256) % 256) as u8,
        (value % 256) as u8,
    ]
}

pub open spec fn spec_encode_record(record: SpecRecord) -> Seq<u8> {
    match record {
        SpecRecord::Regular { offset, payload } => {
            spec_encode_u24(offset) + spec_encode_u16(payload.len()) + payload
        }
        SpecRecord::RunLengthEncoded {
            offset,
            size,
            value,
        } => {
            spec_encode_u24(offset) + spec_encode_u16(0) + spec_encode_u16(size) + seq![value]
        }
    }
}

pub open spec fn spec_encode_records(records: Seq<SpecRecord>) -> Seq<u8> {
    records.fold_left(
        Seq::empty(),
        |acc: Seq<u8>, record: SpecRecord| acc + spec_encode_record(record),
    )
}

pub open spec fn spec_encode(patch: SpecPatch) -> Seq<u8> {
    let trailer = match patch.truncate {
        Some(limit) => spec_encode_u24(limit),
        None => Seq::empty(),
    };
    MAGIC_HEADER@ + spec_encode_records(patch.records) + EOF_MARKER@ + trailer
}

pub open spec fn spec_apply_record(rom: Seq<u8>, record: SpecRecord) -> Seq<u8> {
    let offset = record.offset();
    let end = record.end();
    let new_len = max(rom.len() as int, end as int) as nat;
    Seq::new(
        new_len,
        |i: int|
            if offset <= i < end {
                match record {
                    SpecRecord::Regular { payload, .. } => payload[i - offset],
                    SpecRecord::RunLengthEncoded { value, .. } => value,
                }
            } else if i < rom.len() {
                rom[i]
            } else {
                0u8
            },
    )
}

pub open spec fn spec_apply_records(source: Seq<u8>, records: Seq<SpecRecord>) -> Seq<u8> {
    records.fold_left(
        source,
        |rom: Seq<u8>, record: SpecRecord| spec_apply_record(rom, record),
    )
}

pub open spec fn spec_apply(source: Seq<u8>, patch: SpecPatch) -> Seq<u8> {
    let applied = spec_apply_records(source, patch.records);
    match patch.truncate {
        Some(limit) => applied.take(min(applied.len() as int, limit as int)),
        None => applied,
    }
}

}
