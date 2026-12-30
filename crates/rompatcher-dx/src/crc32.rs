//! CRC-32/ISO-HDLC (IEEE 802.3) checksum.

const CRC32_FINAL_XOR: u32 = 0xFFFF_FFFF;

const CRC32_INIT: u32 = 0xFFFF_FFFF;

const CRC32_POLY: u32 = 0xEDB8_8320;

const CRC32_TABLE: [u32; 256] = build_crc32_table();

const fn build_crc32_table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut idx: usize = 0;
    while idx < 256 {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "idx < 256 fits in u8"
        )]
        let byte = idx as u8;
        #[expect(clippy::indexing_slicing, reason = "idx < 256 == table.len()")]
        {
            table[idx] = crc32_table_entry(byte);
        }
        #[expect(clippy::arithmetic_side_effects, reason = "idx < 256")]
        {
            idx += 1;
        }
    }
    table
}

/// Computes the CRC-32/ISO-HDLC checksum of `bytes`.
#[must_use]
pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = CRC32_INIT;
    for &byte in bytes {
        #[expect(clippy::as_conversions, reason = "masked to 0xFF so value fits in u8")]
        let table_byte = ((crc ^ u32::from(byte)) & 0xFF_u32) as u8;
        let table_idx = usize::from(table_byte);
        #[expect(
            clippy::indexing_slicing,
            reason = "table_idx < 256 == CRC32_TABLE.len()"
        )]
        {
            crc = (crc >> 8_u32) ^ CRC32_TABLE[table_idx];
        }
    }
    crc ^ CRC32_FINAL_XOR
}

const fn crc32_bit(crc: u32) -> u32 {
    if (crc & 1_u32) != 0_u32 {
        (crc >> 1_u32) ^ CRC32_POLY
    } else {
        crc >> 1_u32
    }
}

const fn crc32_table_entry(byte: u8) -> u32 {
    #[expect(clippy::as_conversions, reason = "u32::from is not const on MSRV 1.85")]
    let c0 = byte as u32;
    let c1 = crc32_bit(c0);
    let c2 = crc32_bit(c1);
    let c3 = crc32_bit(c2);
    let c4 = crc32_bit(c3);
    let c5 = crc32_bit(c4);
    let c6 = crc32_bit(c5);
    let c7 = crc32_bit(c6);
    crc32_bit(c7)
}
