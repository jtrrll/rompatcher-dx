use std::num::{NonZeroU16, NonZeroU32};

use super::{MAX_OFFSET, MAX_RECORD_LEN};

/// A well-formed abstract IPS patch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Patch {
    records: Vec<Record>,
    truncate: Option<Offset>,
}

impl Patch {
    #[must_use]
    pub(super) const fn new(records: Vec<Record>, truncate: Option<Offset>) -> Self {
        Self { records, truncate }
    }

    #[must_use]
    pub(super) fn records(&self) -> &[Record] {
        self.records.as_slice()
    }

    #[must_use]
    pub(super) const fn truncate(&self) -> Option<Offset> {
        self.truncate
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

#[expect(dead_code, reason = "used once IPS ops are implemented")]
impl Record {
    #[must_use]
    pub(super) fn end(&self) -> u32 {
        self.offset()
            .get()
            .saturating_add(NonZeroU32::from(self.len()).get())
    }

    #[must_use]
    pub(super) fn len(&self) -> NonZeroU16 {
        match self {
            Self::Regular { payload, .. } => payload.len(),
            Self::RunLengthEncoded { size, .. } => *size,
        }
    }

    #[must_use]
    pub(super) const fn offset(&self) -> Offset {
        match self {
            Self::Regular { offset, .. } | Self::RunLengthEncoded { offset, .. } => *offset,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Offset(u32);

impl Offset {
    #[must_use]
    pub(super) const fn get(self) -> u32 {
        self.0
    }

    pub(super) const fn new(value: u32) -> Option<Self> {
        if value <= MAX_OFFSET {
            Some(Self(value))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Payload(Vec<u8>);

impl Payload {
    #[must_use]
    pub(super) fn as_slice(&self) -> &[u8] {
        self.0.as_slice()
    }

    #[must_use]
    pub(super) fn len(&self) -> NonZeroU16 {
        #[expect(
            clippy::expect_used,
            reason = "Payload::new enforces len <= MAX_RECORD_LEN"
        )]
        let len = u16::try_from(self.0.len()).expect("Payload length fits in u16");
        #[expect(
            clippy::expect_used,
            reason = "Payload::new enforces non-empty payload"
        )]
        NonZeroU16::new(len).expect("Payload is non-empty")
    }

    pub(super) fn new(bytes: Vec<u8>) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > usize::from(MAX_RECORD_LEN) {
            return None;
        }
        Some(Self(bytes))
    }
}
