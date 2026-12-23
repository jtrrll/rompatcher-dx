use std::num::NonZeroU16;

use super::{MAX_OFFSET, MAX_RECORD_LEN};

/// A well-formed abstract IPS patch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Patch {
    records: Vec<Record>,
    truncate: Option<Offset>,
}

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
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

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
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

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
impl Record {
    #[must_use]
    pub(super) fn end(&self) -> u32 {
        self.offset().get().saturating_add(u32::from(self.len()))
    }

    #[must_use]
    pub(super) fn len(&self) -> u16 {
        match self {
            Self::Regular { payload, .. } => payload.len(),
            Self::RunLengthEncoded { size, .. } => size.get(),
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

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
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

#[expect(dead_code, reason = "used once IPS codec and ops are implemented")]
impl Payload {
    #[must_use]
    pub(super) fn as_slice(&self) -> &[u8] {
        self.0.as_slice()
    }

    #[must_use]
    pub(super) fn len(&self) -> u16 {
        u16::try_from(self.0.len()).unwrap_or(MAX_RECORD_LEN)
    }

    pub(super) fn new(bytes: Vec<u8>) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > usize::from(MAX_RECORD_LEN) {
            return None;
        }
        Some(Self(bytes))
    }
}
