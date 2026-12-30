//! Tests for the UPS patch format.

use rompatcher_dx::ups::MAGIC_HEADER;
use vstd as _;

#[cfg(test)]
mod codec;
#[cfg(test)]
mod ops;

fn build_patch_bytes(
    source_size: u64,
    target_size: u64,
    body_records: &[u8],
    source_crc32: u32,
    target_crc32: u32,
) -> Vec<u8> {
    let mut raw = MAGIC_HEADER.to_vec();
    encode_vlv(source_size, &mut raw);
    encode_vlv(target_size, &mut raw);
    raw.extend_from_slice(body_records);
    raw.extend_from_slice(&source_crc32.to_le_bytes());
    raw.extend_from_slice(&target_crc32.to_le_bytes());
    let patch_crc = ref_crc32(&raw);
    raw.extend_from_slice(&patch_crc.to_le_bytes());
    raw
}

fn encode_vlv(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let digit = u8::try_from(value & 0x7F_u64).unwrap_or(0);
        let quot = value >> 7_u64;
        if quot == 0 {
            out.push(0x80_u8 | digit);
            return;
        }
        out.push(digit);
        value = quot.saturating_sub(1);
    }
}

fn ref_crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8_u8 {
            crc = if (crc & 1_u32) != 0 {
                (crc >> 1_u32) ^ 0xEDB8_8320_u32
            } else {
                crc >> 1_u32
            };
        }
    }
    crc ^ 0xFFFF_FFFF_u32
}
