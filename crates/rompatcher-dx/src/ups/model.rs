use vstd::prelude::*;
use vstd::slice::slice_to_vec;

#[cfg(verus_only)]
use super::spec::{SpecPatch, SpecRecord, spec_max_size, spec_records_well_formed};

verus! {

/// A well-formed abstract UPS patch.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Patch {
    source_size: u64,
    target_size: u64,
    records: Vec<Record>,
    source_crc32: u32,
    target_crc32: u32,
}

impl Clone for Patch {
    fn clone(&self) -> (cloned: Self)
        ensures
            cloned@ == self@,
    {
        proof {
            use_type_invariant(self);
        }
        let mut cloned_records: Vec<Record> = Vec::with_capacity(self.records.len());
        let mut idx: usize = 0;
        while idx < self.records.len()
            invariant
                idx <= self.records@.len(),
                spec_records(cloned_records@) =~= spec_records(self.records@).take(idx as int),
            decreases self.records@.len() - idx,
        {
            #[expect(
                clippy::indexing_slicing,
                reason = "Verus proves idx < self.records.len()"
            )]
            let record = &self.records[idx];
            let cloned_record = record.clone_record();
            let ghost old_cloned = spec_records(cloned_records@);
            cloned_records.push(cloned_record);
            proof {
                assert(spec_records(cloned_records@) =~= old_cloned.push(record.spec_view()));
                assert(spec_records(self.records@).take((idx + 1) as int) =~= spec_records(
                    self.records@,
                ).take(idx as int).push(record.spec_view()));
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "Verus proves idx < self.records.len() <= usize::MAX"
            )]
            {
                idx += 1;
            }
        }
        proof {
            assert(spec_records(self.records@).take(self.records@.len() as int) =~= spec_records(
                self.records@,
            ));
        }
        Self::new(
            self.source_size,
            self.target_size,
            cloned_records,
            self.source_crc32,
            self.target_crc32,
        )
    }
}

#[cfg(verus_only)]
impl View for Patch {
    type V = SpecPatch;

    closed spec fn view(&self) -> SpecPatch {
        SpecPatch {
            source_size: self.source_size as nat,
            target_size: self.target_size as nat,
            records: spec_records(self.records@),
            source_crc32: self.source_crc32,
            target_crc32: self.target_crc32,
        }
    }
}

impl Default for Patch {
    fn default() -> (patch: Self)
        ensures
            patch@ == (SpecPatch {
                source_size: 0,
                target_size: 0,
                records: Seq::empty(),
                source_crc32: 0,
                target_crc32: 0,
            }),
            patch@.well_formed(),
    {
        let records = Vec::new();
        proof {
            assert(spec_records(records@) =~= Seq::empty());
        }
        Self::new(0, 0, records, 0, 0)
    }
}

impl Patch {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self@.well_formed()
    }

    pub(super) proof fn lemma_well_formed(tracked &self)
        ensures
            self@.well_formed(),
    {
        use_type_invariant(self);
    }

    #[must_use]
    pub(super) const fn new(
        source_size: u64,
        target_size: u64,
        records: Vec<Record>,
        source_crc32: u32,
        target_crc32: u32,
    ) -> (patch: Self)
        requires
            spec_records_well_formed(
                spec_records(records@),
                0,
                spec_max_size(source_size as nat, target_size as nat),
            ),
        ensures
            patch@ == (SpecPatch {
                source_size: source_size as nat,
                target_size: target_size as nat,
                records: spec_records(records@),
                source_crc32,
                target_crc32,
            }),
            patch@.well_formed(),
    {
        Self {
            source_size,
            target_size,
            records,
            source_crc32,
            target_crc32,
        }
    }

    #[must_use]
    pub(super) fn records(&self) -> (records: &[Record])
        ensures
            spec_records(records@) == self@.records,
            spec_records_well_formed(spec_records(records@), 0, self@.max_size()),
    {
        proof {
            use_type_invariant(self);
        }
        self.records.as_slice()
    }

    #[must_use]
    pub(super) const fn source_crc32(&self) -> (crc: u32)
        ensures
            crc == self@.source_crc32,
    {
        self.source_crc32
    }

    #[must_use]
    pub(super) const fn source_size(&self) -> (size: u64)
        ensures
            size as nat == self@.source_size,
    {
        self.source_size
    }

    #[must_use]
    pub(super) const fn target_crc32(&self) -> (crc: u32)
        ensures
            crc == self@.target_crc32,
    {
        self.target_crc32
    }

    #[must_use]
    pub(super) const fn target_size(&self) -> (size: u64)
        ensures
            size as nat == self@.target_size,
    {
        self.target_size
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct Record {
    skip: u64,
    xor_bytes: Vec<u8>,
}

impl Record {
    pub(super) closed spec fn spec_view(self) -> SpecRecord {
        SpecRecord {
            skip: self.skip as nat,
            xor_bytes: self.xor_bytes@,
        }
    }

    #[must_use]
    pub(super) fn clone_record(&self) -> (cloned: Self)
        ensures
            cloned.spec_view() == self.spec_view(),
    {
        let bytes = slice_to_vec(self.xor_bytes.as_slice());
        Self::new(self.skip, bytes)
    }

    #[must_use]
    pub(super) const fn new(skip: u64, xor_bytes: Vec<u8>) -> (record: Self)
        ensures
            record.spec_view() == (SpecRecord {
                skip: skip as nat,
                xor_bytes: xor_bytes@,
            }),
    {
        Self { skip, xor_bytes }
    }

    #[must_use]
    pub(super) const fn skip(&self) -> (skip: u64)
        ensures
            skip as nat == self.spec_view().skip,
    {
        self.skip
    }

    #[must_use]
    pub(super) fn xor_bytes(&self) -> (bytes: &[u8])
        ensures
            bytes@ == self.spec_view().xor_bytes,
    {
        self.xor_bytes.as_slice()
    }
}

pub(super) open spec fn spec_records(records: Seq<Record>) -> Seq<SpecRecord> {
    records.map(|_idx: int, record: Record| record.spec_view())
}

pub(super) open spec fn spec_records_end_pos(records: Seq<SpecRecord>, pos: nat) -> nat
    decreases records.len(),
{
    if records.len() == 0 {
        pos
    } else {
        let r = records[0];
        spec_records_end_pos(records.skip(1), pos + r.skip + r.xor_bytes.len() + 1)
    }
}

pub(super) proof fn lemma_records_well_formed_push(
    records: Seq<SpecRecord>,
    pos: nat,
    max_size: nat,
    record: SpecRecord,
)
    requires
        spec_records_well_formed(records, pos, max_size),
        record.xor_bytes.all(|b: u8| b != 0u8),
        spec_records_end_pos(records, pos) < max_size,
        record.skip < max_size - spec_records_end_pos(records, pos),
        record.xor_bytes.len() <= max_size - (spec_records_end_pos(records, pos) + record.skip),
    ensures
        spec_records_well_formed(records.push(record), pos, max_size),
        spec_records_end_pos(records.push(record), pos) == spec_records_end_pos(records, pos)
            + record.skip + record.xor_bytes.len() + 1,
    decreases records.len(),
{
    if records.len() == 0 {
        let next_pos = pos + record.skip + record.xor_bytes.len() + 1;
        assert(records.push(record).len() == 1);
        assert(records.push(record)[0] == record);
        assert(records.push(record).skip(1) =~= Seq::empty());
        assert(spec_records_well_formed(Seq::empty(), next_pos, max_size));
        assert(spec_records_end_pos(Seq::empty(), next_pos) == next_pos);
    } else {
        let r = records[0];
        let next_pos = pos + r.skip + r.xor_bytes.len() + 1;
        assert(records.push(record)[0] == r);
        assert(records.push(record).skip(1) =~= records.skip(1).push(record));
        lemma_records_well_formed_push(records.skip(1), next_pos, max_size, record);
    }
}

}
