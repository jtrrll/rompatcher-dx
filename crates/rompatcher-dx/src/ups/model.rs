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
    spans: Vec<RecordSpan>,
    xor_data: Vec<u8>,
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
        let spans = slice_to_vec(self.spans.as_slice());
        let xor_data = slice_to_vec(self.xor_data.as_slice());
        Self::new(
            self.source_size,
            self.target_size,
            spans,
            xor_data,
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
            records: spec_records(self.spans@, self.xor_data@),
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
        let spans = Vec::new();
        let xor_data = Vec::new();
        proof {
            assert(spec_records(spans@, xor_data@) =~= Seq::empty());
        }
        Self::new(0, 0, spans, xor_data, 0, 0)
    }
}

impl Patch {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        &&& spec_spans_valid(self.spans@, self.xor_data@.len())
        &&& self@.well_formed()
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
        spans: Vec<RecordSpan>,
        xor_data: Vec<u8>,
        source_crc32: u32,
        target_crc32: u32,
    ) -> (patch: Self)
        requires
            spec_spans_valid(spans@, xor_data@.len()),
            spec_records_well_formed(
                spec_records(spans@, xor_data@),
                0,
                spec_max_size(source_size as nat, target_size as nat),
            ),
        ensures
            patch@ == (SpecPatch {
                source_size: source_size as nat,
                target_size: target_size as nat,
                records: spec_records(spans@, xor_data@),
                source_crc32,
                target_crc32,
            }),
            patch@.well_formed(),
    {
        Self {
            source_size,
            target_size,
            spans,
            xor_data,
            source_crc32,
            target_crc32,
        }
    }

    #[must_use]
    pub(super) fn record_count(&self) -> (count: usize)
        ensures
            count == self@.records.len(),
    {
        self.spans.len()
    }

    #[must_use]
    pub(super) fn record_skip(&self, idx: usize) -> (skip: u64)
        requires
            idx < self@.records.len(),
        ensures
            skip as nat == self@.records[idx as int].skip,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < self.spans.len()"
        )]
        self.spans[idx].skip
    }

    #[must_use]
    pub(super) fn record_xor_bytes(&self, idx: usize) -> (bytes: &[u8])
        requires
            idx < self@.records.len(),
        ensures
            bytes@ =~= self@.records[idx as int].xor_bytes,
    {
        proof {
            use_type_invariant(self);
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < self.spans.len() and xor_start <= xor_end <= self.xor_data.len()"
        )]
        let span = self.spans[idx];
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves span.xor_start <= span.xor_end <= self.xor_data.len()"
        )]
        &self.xor_data.as_slice()[span.xor_start..span.xor_end]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct RecordSpan {
    skip: u64,
    xor_start: usize,
    xor_end: usize,
}

impl RecordSpan {
    #[must_use]
    pub(super) const fn new(skip: u64, xor_start: usize, xor_end: usize) -> (span: Self)
        requires
            xor_start <= xor_end,
        ensures
            span.spec_skip() == skip,
            span.spec_xor_start() == xor_start,
            span.spec_xor_end() == xor_end,
    {
        Self {
            skip,
            xor_start,
            xor_end,
        }
    }

    pub(super) closed spec fn spec_skip(self) -> nat {
        self.skip as nat
    }

    pub(super) closed spec fn spec_view(self, xor_data: Seq<u8>) -> SpecRecord {
        SpecRecord {
            skip: self.skip as nat,
            xor_bytes: xor_data.subrange(self.xor_start as int, self.xor_end as int),
        }
    }

    pub(super) closed spec fn spec_xor_end(self) -> nat {
        self.xor_end as nat
    }

    pub(super) closed spec fn spec_xor_start(self) -> nat {
        self.xor_start as nat
    }
}

pub(super) open spec fn spec_records(
    spans: Seq<RecordSpan>,
    xor_data: Seq<u8>,
) -> Seq<SpecRecord> {
    spans.map(|_idx: int, span: RecordSpan| span.spec_view(xor_data))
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

pub(super) open spec fn spec_spans_valid(spans: Seq<RecordSpan>, data_len: nat) -> bool {
    forall|i: int|
        0 <= i < spans.len() ==> {
            &&& (#[trigger] spans[i]).spec_xor_start() <= spans[i].spec_xor_end()
            &&& spans[i].spec_xor_end() <= data_len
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

pub(super) proof fn lemma_spans_push(
    spans: Seq<RecordSpan>,
    old_data: Seq<u8>,
    new_data: Seq<u8>,
    span: RecordSpan,
)
    requires
        spec_spans_valid(spans, old_data.len()),
        old_data.len() <= new_data.len(),
        new_data.take(old_data.len() as int) =~= old_data,
        span.spec_xor_start() <= span.spec_xor_end() <= new_data.len(),
    ensures
        spec_spans_valid(spans.push(span), new_data.len()),
        span.spec_view(new_data) == (SpecRecord {
            skip: span.spec_skip(),
            xor_bytes: new_data.subrange(span.spec_xor_start() as int, span.spec_xor_end() as int),
        }),
        spec_records(spans.push(span), new_data) =~= spec_records(spans, old_data).push(
            span.spec_view(new_data),
        ),
{
    assert forall|i: int| 0 <= i < spans.len() implies (#[trigger] spans.push(span)[i]).spec_view(
        new_data,
    ) == spans[i].spec_view(old_data) by {
        assert(spans.push(span)[i] == spans[i]);
        assert(new_data.subrange(spans[i].xor_start as int, spans[i].xor_end as int)
            =~= old_data.subrange(spans[i].xor_start as int, spans[i].xor_end as int));
    };
}

}
