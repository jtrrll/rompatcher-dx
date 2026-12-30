use std::error::Error;
use std::fmt::{Debug, Display};
use std::hash::Hash;

use proptest::collection::vec;
use proptest::prelude::*;

use rompatcher_dx::ups::*;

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

fn valid_patch_bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    (
        0_u64..=1024_u64,
        0_u64..=1024_u64,
        vec((0_u64..=200_u64, vec(1_u8..=255_u8, 0..=24)), 0..=12),
        any::<u32>(),
        any::<u32>(),
    )
        .prop_map(|(source_size, target_size, candidates, src_crc, dst_crc)| {
            let max_size = u128::from(source_size.max(target_size));
            let mut body = Vec::new();
            let mut pos = 0_u128;
            for (raw_skip, xor_bytes) in candidates {
                let Some(rem) = max_size.checked_sub(pos) else {
                    break;
                };
                if rem == 0 {
                    break;
                }
                let max_skip = u64::try_from(rem.saturating_sub(1)).unwrap_or(u64::MAX);
                let skip = raw_skip.min(max_skip);
                let start = pos.saturating_add(u128::from(skip));
                let max_xor = usize::try_from(max_size.saturating_sub(start)).unwrap_or(usize::MAX);
                let xor_len = xor_bytes.len().min(max_xor);
                encode_vlv(skip, &mut body);
                if let Some(slice) = xor_bytes.get(..xor_len) {
                    body.extend_from_slice(slice);
                }
                body.push(0x00);
                pos = start
                    .saturating_add(u128::try_from(xor_len).unwrap_or(0))
                    .saturating_add(1);
            }
            build_patch_bytes(source_size, target_size, &body, src_crc, dst_crc)
        })
}

#[test]
fn decode_accepts_empty_xor_run_record() {
    let rom = [0x42_u8];
    let rom_crc = ref_crc32(&rom);
    let mut body = Vec::new();
    encode_vlv(0, &mut body);
    body.push(0x00);
    let raw = build_patch_bytes(1, 1, &body, rom_crc, rom_crc);

    let decoded = decode(&raw);
    assert!(decoded.is_ok());
    if let Ok(patch) = decoded {
        assert_eq!(encode(&patch), Ok(raw));
        assert_eq!(apply(&rom, &patch), Ok(rom.to_vec()));
    }
}

#[test]
fn decode_accepts_max_vlv_sizes_and_boundary_record() {
    let mut body = Vec::new();
    encode_vlv(MAX_VLV.saturating_sub(1), &mut body);
    body.push(0xFF);
    body.push(0x00);
    let raw = build_patch_bytes(MAX_VLV, MAX_VLV, &body, 0, 0);

    let decoded = decode(&raw);
    assert!(decoded.is_ok());
    if let Ok(patch) = decoded {
        assert_eq!(encode(&patch), Ok(raw));
    }
}

#[test]
fn decode_rejects_overflowing_vlv() {
    let mut raw = MAGIC_HEADER.to_vec();
    // 10-byte bijective base-128 encoding of 2^64 (overflows u64 by 1).
    raw.extend_from_slice(&[0x00, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x81]);
    encode_vlv(0, &mut raw);
    raw.extend_from_slice(&0_u32.to_le_bytes());
    raw.extend_from_slice(&0_u32.to_le_bytes());
    let patch_crc = ref_crc32(&raw);
    raw.extend_from_slice(&patch_crc.to_le_bytes());

    assert_eq!(decode(&raw).ok(), None);
}

#[test]
fn decode_rejects_record_after_max_vlv_cursor_end() {
    let mut body = Vec::new();
    encode_vlv(MAX_VLV.saturating_sub(1), &mut body);
    body.push(0xAA);
    body.push(0x00);
    // Cursor is now MAX_VLV + 1; any subsequent record must be rejected.
    encode_vlv(0, &mut body);
    body.push(0x00);
    let raw = build_patch_bytes(MAX_VLV, MAX_VLV, &body, 0, 0);

    assert_eq!(decode(&raw).ok(), None);
}

#[test]
fn decode_rejects_record_exceeding_max_size() {
    let mut body_skip_oob = Vec::new();
    encode_vlv(4, &mut body_skip_oob);
    body_skip_oob.push(0x00);
    let raw_skip = build_patch_bytes(4, 3, &body_skip_oob, 0, 0);
    assert_eq!(decode(&raw_skip).ok(), None);

    let mut body_xor_oob = Vec::new();
    encode_vlv(2, &mut body_xor_oob);
    body_xor_oob.extend_from_slice(&[0x01, 0x02, 0x03, 0x00]);
    let raw_xor = build_patch_bytes(4, 3, &body_xor_oob, 0, 0);
    assert_eq!(decode(&raw_xor).ok(), None);
}

#[test]
fn decode_rejects_unterminated_record() {
    let mut body = Vec::new();
    encode_vlv(0, &mut body);
    body.extend_from_slice(&[0x01, 0x02]);
    let raw = build_patch_bytes(4, 4, &body, 0, 0);

    assert_eq!(decode(&raw).ok(), None);
}

#[test]
fn decode_verifies_crc32_check_value() {
    let created = create(b"123456789", b"");
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let len = raw.len();
        assert!(len >= MIN_PATCH_LEN);
        assert_eq!(
            raw.get(len.saturating_sub(12)..len.saturating_sub(8)),
            Some(0xCBF4_3926_u32.to_le_bytes().as_slice())
        );
        assert_eq!(
            raw.get(len.saturating_sub(8)..len.saturating_sub(4)),
            Some(0_u32.to_le_bytes().as_slice())
        );
        if let Some(without_patch_crc) = raw.get(..len.saturating_sub(4)) {
            assert_eq!(
                raw.get(len.saturating_sub(4)..),
                Some(ref_crc32(without_patch_crc).to_le_bytes().as_slice())
            );
        }
    }
}

#[test]
fn patch_implements_common_traits() {
    const fn assert_patch_traits<T>()
    where
        T: Debug + Default + Clone + PartialEq + Eq + Hash + Send + Sync + Unpin,
    {
    }
    const fn assert_error_traits<T>()
    where
        T: Debug + Display + Error + Clone + Copy + PartialEq + Eq + Hash + Send + Sync + Unpin,
    {
    }
    assert_patch_traits::<Patch>();
    assert_error_traits::<PatchError>();

    let empty = Patch::default();
    let expected = build_patch_bytes(0, 0, &[], 0, 0);
    assert_eq!(expected.len(), MIN_PATCH_LEN);
    assert_eq!(apply(b"", &empty), Ok(Vec::new()));
    assert_eq!(apply(b"non-empty", &empty).ok(), None);
    assert_eq!(Vec::<u8>::try_from(&empty), Ok(expected.clone()));
    assert_eq!(Patch::try_from(expected.as_slice()), Ok(empty.clone()));
    assert_eq!(Vec::<u8>::try_from(empty), Ok(expected));
}

proptest! {
    #[test]
    fn decode_encode_arbitrary_bytes_round_trip(bytes in any::<Vec<u8>>()) {
        if let Ok(patch) = decode(&bytes) {
            prop_assert_eq!(encode(&patch), Ok(bytes));
        }
    }

    #[test]
    fn decode_encode_valid_patch_round_trip(bytes in valid_patch_bytes_strategy()) {
        let decoded = decode(&bytes);
        prop_assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            prop_assert_eq!(encode(&patch), Ok(bytes));
        }
    }

    #[test]
    fn decode_rejects_any_single_bit_flip(
        mut bytes in valid_patch_bytes_strategy(),
        byte_idx in any::<usize>(),
        bit in 0_u8..8_u8,
    ) {
        if let Some(idx) = byte_idx.checked_rem(bytes.len())
            && let Some(slot) = bytes.get_mut(idx)
        {
            *slot ^= 1_u8 << bit;
        }
        prop_assert!(decode(&bytes).is_err());
    }

    #[test]
    fn decode_rejects_short_input(bytes in vec(any::<u8>(), 0..MIN_PATCH_LEN)) {
        prop_assert!(decode(&bytes).is_err());
    }
}
