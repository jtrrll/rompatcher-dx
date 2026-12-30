//! CRC-32/ISO-HDLC (IEEE 802.3) checksum.

use vstd::prelude::*;

verus! {

const CRC32_FINAL_XOR: u32 = 0xFFFF_FFFF;

const CRC32_INIT: u32 = 0xFFFF_FFFF;

const CRC32_POLY: u32 = 0xEDB8_8320;

exec const CRC32_TABLE: [u32; 256]
    ensures
        forall|b: u8| #[trigger] CRC32_TABLE[b as int] == spec_crc32_byte(0_u32, b),
{
    build_crc32_table()
}

/// Single reflected CRC-32 bit step.
pub(super) open spec fn spec_crc32_bit(crc: u32) -> u32 {
    if (crc & 1_u32) != 0_u32 {
        (crc >> 1_u32) ^ 0xEDB8_8320_u32
    } else {
        crc >> 1_u32
    }
}

/// Processes one byte through the reflected CRC-32 state machine.
pub(super) open spec fn spec_crc32_byte(crc: u32, byte: u8) -> u32 {
    let c0 = crc ^ (byte as u32);
    let c1 = spec_crc32_bit(c0);
    let c2 = spec_crc32_bit(c1);
    let c3 = spec_crc32_bit(c2);
    let c4 = spec_crc32_bit(c3);
    let c5 = spec_crc32_bit(c4);
    let c6 = spec_crc32_bit(c5);
    let c7 = spec_crc32_bit(c6);
    spec_crc32_bit(c7)
}

/// Processes a byte sequence through the CRC-32 state machine starting from `crc`.
pub(super) open spec fn spec_crc32_update(crc: u32, bytes: Seq<u8>) -> u32 {
    bytes.fold_left(crc, |acc: u32, byte: u8| spec_crc32_byte(acc, byte))
}

/// Computes the CRC-32/ISO-HDLC checksum of `bytes`.
pub(super) open spec fn spec_crc32(bytes: Seq<u8>) -> u32 {
    spec_crc32_update(0xFFFF_FFFF_u32, bytes) ^ 0xFFFF_FFFF_u32
}

const fn build_crc32_table() -> (table: [u32; 256])
    ensures
        forall|b: u8| #[trigger] table[b as int] == spec_crc32_byte(0_u32, b),
{
    let mut table = [0_u32; 256];
    let mut idx: usize = 0;
    while idx < 256
        invariant
            idx <= 256,
            forall|j: int| 0 <= j < idx ==> #[trigger] table[j] == spec_crc32_byte(0_u32, j as u8),
        decreases 256 - idx,
    {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "Verus proves idx < 256 so idx fits in u8"
        )]
        let byte = idx as u8;
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < 256 == table.len()"
        )]
        {
            table[idx] = crc32_table_entry(byte);
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < 256"
        )]
        {
            idx += 1;
        }
    }
    table
}

/// Computes the CRC-32/ISO-HDLC checksum of `bytes`.
#[must_use]
pub(super) fn crc32(bytes: &[u8]) -> (checksum: u32)
    ensures
        checksum == spec_crc32(bytes@),
{
    let mut crc = CRC32_INIT;
    let mut idx: usize = 0;
    while idx < bytes.len()
        invariant
            idx <= bytes@.len(),
            crc == spec_crc32_update(CRC32_INIT, bytes@.take(idx as int)),
        decreases bytes@.len() - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < bytes.len()"
        )]
        let byte = bytes[idx];
        #[expect(
            clippy::as_conversions,
            reason = "masked to 0xFF so value fits in u8"
        )]
        let table_byte = ((crc ^ u32::from(byte)) & 0xFF_u32) as u8;
        let table_idx = usize::from(table_byte);
        proof {
            lemma_crc32_byte_table_split(crc, byte);
            assert(bytes@.take((idx + 1) as int).drop_last() =~= bytes@.take(idx as int));
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves table_idx < 256 == CRC32_TABLE.len()"
        )]
        {
            crc = (crc >> 8_u32) ^ CRC32_TABLE[table_idx];
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < bytes.len() <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }
    proof {
        assert(bytes@.take(bytes@.len() as int) =~= bytes@);
    }
    crc ^ CRC32_FINAL_XOR
}

const fn crc32_bit(crc: u32) -> (next: u32)
    ensures
        next == spec_crc32_bit(crc),
{
    if (crc & 1_u32) != 0_u32 {
        (crc >> 1_u32) ^ CRC32_POLY
    } else {
        crc >> 1_u32
    }
}

const fn crc32_table_entry(byte: u8) -> (entry: u32)
    ensures
        entry == spec_crc32_byte(0_u32, byte),
{
    #[expect(
        clippy::as_conversions,
        reason = "u32::from is not const on MSRV 1.85"
    )]
    let c0 = byte as u32;
    let c1 = crc32_bit(c0);
    let c2 = crc32_bit(c1);
    let c3 = crc32_bit(c2);
    let c4 = crc32_bit(c3);
    let c5 = crc32_bit(c4);
    let c6 = crc32_bit(c5);
    let c7 = crc32_bit(c6);
    let entry = crc32_bit(c7);
    proof {
        assert(0_u32 ^ (byte as u32) == byte as u32) by (bit_vector);
    }
    entry
}

proof fn lemma_crc32_byte_table_split(crc: u32, byte: u8)
    ensures
        spec_crc32_byte(crc, byte) == (crc >> 8_u32) ^ spec_crc32_byte(
            0_u32,
            ((crc ^ (byte as u32)) & 0xFF_u32) as u8,
        ),
{
    assert(spec_crc32_byte(crc, byte) == (crc >> 8_u32) ^ spec_crc32_byte(
        0_u32,
        ((crc ^ (byte as u32)) & 0xFF_u32) as u8,
    )) by (bit_vector);
}

}
