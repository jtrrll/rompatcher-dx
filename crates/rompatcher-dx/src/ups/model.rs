/// A validated UPS patch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Patch {
    source_size: u64,
    target_size: u64,
    records: Vec<Record>,
    source_crc32: u32,
    target_crc32: u32,
}

impl Default for Patch {
    fn default() -> Self {
        Self::new(0, 0, Vec::new(), 0, 0)
    }
}

impl Patch {
    #[must_use]
    pub(super) const fn new(
        source_size: u64,
        target_size: u64,
        records: Vec<Record>,
        source_crc32: u32,
        target_crc32: u32,
    ) -> Self {
        Self {
            source_size,
            target_size,
            records,
            source_crc32,
            target_crc32,
        }
    }

    #[must_use]
    pub(super) fn records(&self) -> &[Record] {
        self.records.as_slice()
    }

    #[must_use]
    pub(super) const fn source_crc32(&self) -> u32 {
        self.source_crc32
    }

    #[must_use]
    pub(super) const fn source_size(&self) -> u64 {
        self.source_size
    }

    #[must_use]
    pub(super) const fn target_crc32(&self) -> u32 {
        self.target_crc32
    }

    #[must_use]
    pub(super) const fn target_size(&self) -> u64 {
        self.target_size
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Record {
    skip: u64,
    xor_bytes: Vec<u8>,
}

impl Record {
    #[must_use]
    pub(super) const fn new(skip: u64, xor_bytes: Vec<u8>) -> Self {
        Self { skip, xor_bytes }
    }

    #[must_use]
    pub(super) const fn skip(&self) -> u64 {
        self.skip
    }

    #[must_use]
    pub(super) fn xor_bytes(&self) -> &[u8] {
        self.xor_bytes.as_slice()
    }
}
