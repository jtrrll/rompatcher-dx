//! CRC-32/ISO-HDLC (IEEE 802.3) checksum.

use vstd::prelude::*;

verus! {

/// Single reflected CRC-32 bit step.
pub open spec fn spec_crc32_bit(crc: u32) -> u32 {
    if (crc & 1_u32) != 0_u32 {
        (crc >> 1_u32) ^ 0xEDB8_8320_u32
    } else {
        crc >> 1_u32
    }
}

/// Processes one byte through the reflected CRC-32 state machine.
pub open spec fn spec_crc32_byte(crc: u32, byte: u8) -> u32 {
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
pub open spec fn spec_crc32_update(crc: u32, bytes: Seq<u8>) -> u32 {
    bytes.fold_left(crc, |acc: u32, byte: u8| spec_crc32_byte(acc, byte))
}

/// Computes the CRC-32/ISO-HDLC checksum of `bytes`.
pub open spec fn spec_crc32(bytes: Seq<u8>) -> u32 {
    spec_crc32_update(0xFFFF_FFFF_u32, bytes) ^ 0xFFFF_FFFF_u32
}

#[verifier::external_body]
#[must_use]
pub(super) fn crc32(bytes: &[u8]) -> (checksum: u32)
    ensures
        checksum == spec_crc32(bytes@),
{
    crc32fast::hash(bytes)
}

} // verus!
