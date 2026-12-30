use std::num::NonZeroU16;

use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::slice::tracked_borrow;
#[cfg(verus_only)]
use vstd::std_specs::vec::tracked_borrow_slice;

#[cfg(verus_only)]
use super::spec::{SpecPatch, SpecRecord};
use super::{MAX_OFFSET, MAX_RECORD_LEN};

verus! {

/// A well-formed abstract IPS patch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[verifier::allow(autoderive_clone_without_spec)]
pub struct Patch {
    records: Vec<Record>,
    truncate: Option<Offset>,
}

#[cfg(verus_only)]
impl View for Patch {
    type V = SpecPatch;

    closed spec fn view(&self) -> SpecPatch {
        SpecPatch {
            records: spec_records(self.records@),
            truncate: match self.truncate {
                Some(offset) => Some(offset.get() as nat),
                None => None,
            },
        }
    }
}

impl Default for Patch {
    fn default() -> (patch: Self)
        ensures
            patch@ == (SpecPatch {
                records: Seq::empty(),
                truncate: None,
            }),
            patch@.well_formed(),
    {
        let patch = Self::new(Vec::new(), None);
        proof {
            assert(patch@.records =~= Seq::empty());
        }
        patch
    }
}

impl Patch {
    pub(super) proof fn lemma_well_formed(tracked &self)
        ensures
            self@.well_formed(),
    {
        lemma_records_well_formed(&self.records);
        if let Some(ref limit) = self.truncate {
            use_type_invariant(limit);
        }
    }

    #[must_use]
    pub(super) const fn new(records: Vec<Record>, truncate: Option<Offset>) -> (patch: Self)
        ensures
            patch@ == (SpecPatch {
                records: spec_records(records@),
                truncate: match truncate {
                    Some(offset) => Some(offset.get() as nat),
                    None => None,
                },
            }),
            patch@.well_formed(),
    {
        let patch = Self { records, truncate };
        proof {
            patch.lemma_well_formed();
        }
        patch
    }

    #[must_use]
    pub(super) fn records(&self) -> (records: &[Record])
        ensures
            spec_records(records@) == self@.records,
            records@.all(|record: Record| record.spec_view().well_formed()),
    {
        proof {
            lemma_records_well_formed(&self.records);
        }
        self.records.as_slice()
    }

    #[must_use]
    pub(super) const fn truncate(&self) -> (truncate: Option<Offset>)
        ensures
            match truncate {
                Some(offset) => self@.truncate == Some(offset.get() as nat),
                None => self@.truncate.is_none(),
            },
    {
        self.truncate
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[verifier::allow(autoderive_clone_without_spec)]
pub(super) enum Record {
    Regular {
        offset: Offset,
        payload: Payload,
    },
    RunLengthEncoded {
        offset: Offset,
        size: NonZeroU16,
        value: u8,
    },
}

impl Record {
    pub(super) open spec fn spec_view(self) -> SpecRecord {
        match self {
            Self::Regular { offset, payload } => SpecRecord::Regular {
                offset: offset.get() as nat,
                payload: payload.spec_bytes(),
            },
            Self::RunLengthEncoded {
                offset,
                size,
                value,
            } => SpecRecord::RunLengthEncoded {
                offset: offset.get() as nat,
                size: size@ as nat,
                value,
            },
        }
    }

    pub(super) proof fn lemma_well_formed(tracked &self)
        ensures
            self.spec_view().well_formed(),
    {
        match self {
            Self::Regular { offset, payload } => {
                use_type_invariant(offset);
                use_type_invariant(payload);
            }
            Self::RunLengthEncoded { offset, .. } => {
                use_type_invariant(offset);
            }
        }
    }

    #[must_use]
    pub(super) fn end(&self) -> (end: u32)
        ensures
            end as nat == self.spec_view().end(),
    {
        self.offset()
            .get()
            .saturating_add(u32::from(u16::from(self.len())))
    }

    #[must_use]
    pub(super) fn len(&self) -> (len: NonZeroU16)
        ensures
            len@ as nat == self.spec_view().len(),
    {
        match self {
            Self::Regular { payload, .. } => payload.len(),
            Self::RunLengthEncoded { size, .. } => *size,
        }
    }

    #[must_use]
    pub(super) const fn offset(&self) -> (offset: Offset)
        ensures
            offset.get() as nat == self.spec_view().offset(),
    {
        match self {
            Self::Regular { offset, .. } | Self::RunLengthEncoded { offset, .. } => *offset,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Offset(u32);

impl Offset {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        self.0 <= MAX_OFFSET
    }

    pub(super) closed spec fn spec_get(self) -> u32 {
        self.0
    }

    #[must_use]
    #[verifier::when_used_as_spec(spec_get)]
    pub(super) const fn get(self) -> (value: u32)
        ensures
            value == self.spec_get(),
            value <= MAX_OFFSET,
    {
        proof {
            use_type_invariant(&self);
        }
        self.0
    }

    pub(super) const fn new(value: u32) -> (offset: Option<Self>)
        ensures
            match offset {
                Some(ok) => value <= MAX_OFFSET && ok.get() == value,
                None => value > MAX_OFFSET,
            },
    {
        if value <= MAX_OFFSET {
            Some(Self(value))
        } else {
            None
        }
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct Payload(Vec<u8>);

impl Clone for Payload {
    fn clone(&self) -> Self {
        proof {
            use_type_invariant(self);
        }
        Self(self.0.clone())
    }
}

impl Payload {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool {
        1 <= self.0@.len() <= MAX_RECORD_LEN as nat
    }

    pub(super) closed spec fn spec_bytes(self) -> Seq<u8> {
        self.0@
    }

    #[must_use]
    pub(super) fn as_slice(&self) -> (slice: &[u8])
        ensures
            slice@ == self.spec_bytes(),
            1 <= slice@.len() <= MAX_RECORD_LEN as nat,
    {
        proof {
            use_type_invariant(self);
        }
        self.0.as_slice()
    }

    #[must_use]
    pub(super) fn len(&self) -> (len: NonZeroU16)
        ensures
            len@ as nat == self.spec_bytes().len(),
    {
        proof {
            use_type_invariant(self);
        }
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "Verus proves 1 <= self.0.len() <= MAX_RECORD_LEN (u16::MAX)"
        )]
        let raw = self.0.len() as u16;
        #[expect(
            clippy::unwrap_used,
            reason = "Verus proves raw >= 1, so NonZeroU16::new(raw) is always Some"
        )]
        NonZeroU16::new(raw).unwrap()
    }

    pub(super) fn new(bytes: Vec<u8>) -> (payload: Option<Self>)
        ensures
            match payload {
                Some(ok) => 1 <= bytes@.len() <= MAX_RECORD_LEN as nat && ok.spec_bytes() == bytes@,
                None => bytes@.len() == 0 || bytes@.len() > MAX_RECORD_LEN as nat,
            },
    {
        if bytes.is_empty() || bytes.len() > usize::from(MAX_RECORD_LEN) {
            return None;
        }
        Some(Self(bytes))
    }
}

pub(super) open spec fn spec_records(records: Seq<Record>) -> Seq<SpecRecord> {
    records.map_values(|record: Record| record.spec_view())
}

proof fn lemma_records_well_formed(tracked records: &Vec<Record>)
    ensures
        records@.all(|record: Record| record.spec_view().well_formed()),
{
    let tracked slice = tracked_borrow_slice(records);
    lemma_records_prefix_well_formed(slice, slice@.len() as int);
    assert(slice@.take(slice@.len() as int) =~= records@);
}

proof fn lemma_records_prefix_well_formed(tracked slice: &[Record], n: int)
    requires
        0 <= n <= slice@.len(),
    ensures
        slice@.take(n).all(|record: Record| record.spec_view().well_formed()),
    decreases n,
{
    if n > 0 {
        lemma_records_prefix_well_formed(slice, n - 1);
        let tracked rec = tracked_borrow(slice, n - 1);
        rec.lemma_well_formed();
    }
}

}
