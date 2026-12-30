use proptest::collection::vec;
use proptest::prelude::*;

use rompatcher_dx::ups::*;

#[test]
fn apply_forward_and_reverse_on_empty_roms() {
    for (source, target) in [
        (b"".as_slice(), b"".as_slice()),
        (b"".as_slice(), b"hello".as_slice()),
        (b"hello".as_slice(), b"".as_slice()),
    ] {
        let created = create(source, target);
        assert!(created.is_ok());
        if let Ok(raw) = created {
            let decoded = decode(&raw);
            assert!(decoded.is_ok());
            if let Ok(patch) = decoded {
                assert_eq!(apply(source, &patch), Ok(target.to_vec()));
                assert_eq!(apply(target, &patch), Ok(source.to_vec()));
            }
        }
    }
}

#[test]
fn apply_rejects_corrupt_output_checksum() {
    let created = create(b"source", b"target");
    assert!(created.is_ok());
    if let Ok(mut raw) = created {
        let len = raw.len();
        // Flip a bit in target_crc32 and recompute patch_crc32 so decode succeeds.
        if let Some(slot) = raw.get_mut(len.saturating_sub(8)) {
            *slot ^= 0x01;
        }
        if let Some(without_patch_crc) = raw.get(..len.saturating_sub(4)) {
            let new_crc = ref_crc32(without_patch_crc);
            if let Some(crc_slot) = raw.get_mut(len.saturating_sub(4)..) {
                crc_slot.copy_from_slice(&new_crc.to_le_bytes());
            }
        }
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(b"source", &patch).ok(), None);
        }
    }
}

#[test]
fn apply_rejects_mismatched_input() {
    let created = create(b"source", b"target");
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(b"other!", &patch).ok(), None);
            assert_eq!(apply(b"short", &patch).ok(), None);
        }
    }
}

#[test]
fn create_handles_multi_byte_vlv_skips() {
    let len = 17_000_usize;
    let source = vec![0x33_u8; len];
    let mut target = source.clone();
    if let Some(slot) = target.get_mut(200) {
        *slot = 0xAA;
    }
    if let Some(slot) = target.get_mut(16_999) {
        *slot = 0xBB;
    }

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target.clone()));
            assert_eq!(apply(&target, &patch), Ok(source));
        }
    }
}

fn build_non_minimal_patch(source: &[u8], target: &[u8], empty_flags: &[bool]) -> Vec<u8> {
    let max_len = source.len().max(target.len());
    let mut raw = MAGIC_HEADER.to_vec();
    encode_vlv(u64::try_from(source.len()).unwrap_or(u64::MAX), &mut raw);
    encode_vlv(u64::try_from(target.len()).unwrap_or(u64::MAX), &mut raw);

    let mut cursor = 0_usize;
    let mut skip = 0_u64;
    let mut flag_idx = 0_usize;
    while cursor < max_len {
        let s_byte = source.get(cursor).copied().unwrap_or(0);
        let t_byte = target.get(cursor).copied().unwrap_or(0);
        if s_byte == t_byte {
            let emit_empty = empty_flags.get(flag_idx).copied().unwrap_or(false);
            flag_idx = flag_idx.saturating_add(1);
            if emit_empty {
                encode_vlv(skip, &mut raw);
                raw.push(0x00);
                skip = 0;
            } else {
                skip = skip.saturating_add(1);
            }
        } else {
            encode_vlv(skip, &mut raw);
            skip = 0;
            while cursor < max_len {
                let lhs = source.get(cursor).copied().unwrap_or(0);
                let rhs = target.get(cursor).copied().unwrap_or(0);
                if lhs == rhs {
                    break;
                }
                raw.push(lhs ^ rhs);
                cursor = cursor.saturating_add(1);
            }
            raw.push(0x00);
        }
        cursor = cursor.saturating_add(1);
    }

    raw.extend_from_slice(&ref_crc32(source).to_le_bytes());
    raw.extend_from_slice(&ref_crc32(target).to_le_bytes());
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

proptest! {
    #[test]
    fn apply_non_minimal_patch_is_reversible(
        source in vec(any::<u8>(), 0..=128),
        target in vec(any::<u8>(), 0..=128),
        empty_flags in vec(any::<bool>(), 0..=128),
    ) {
        let raw = build_non_minimal_patch(&source, &target, &empty_flags);
        let decoded = decode(&raw);
        prop_assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            let forward = apply(&source, &patch);
            prop_assert_eq!(&forward, &Ok(target.clone()));
            if let Ok(patched) = forward {
                let reversed = apply(&patched, &patch);
                prop_assert_eq!(&reversed, &Ok(source));
                if let Ok(restored) = reversed {
                    prop_assert_eq!(apply(&restored, &patch), Ok(target));
                }
            }
        }
    }

    #[test]
    fn create_apply_round_trip_bidirectional(
        source in any::<Vec<u8>>(),
        target in any::<Vec<u8>>(),
    ) {
        let created = create(&source, &target);
        prop_assert!(created.is_ok());
        if let Ok(raw) = created {
            let max_len = source.len().max(target.len());
            let bound = max_len.saturating_mul(2).saturating_add(38);
            prop_assert!(raw.len() <= bound);

            let decoded = decode(&raw);
            prop_assert!(decoded.is_ok());
            if let Ok(patch) = decoded {
                prop_assert_eq!(apply(&source, &patch), Ok(target.clone()));
                prop_assert_eq!(apply(&target, &patch), Ok(source));
            }
        }
    }

    #[test]
    fn create_growing_and_shrinking_with_trailing_zeros(
        prefix in vec(any::<u8>(), 0..=64),
        trailing_zeros in 1_usize..=64,
    ) {
        let mut padded = prefix.clone();
        padded.resize(prefix.len().saturating_add(trailing_zeros), 0);

        for (source, target) in [(&prefix, &padded), (&padded, &prefix)] {
            let created = create(source, target);
            prop_assert!(created.is_ok());
            if let Ok(raw) = created {
                // Only zero-padding changed, so no XOR records are emitted!
                let decoded = decode(&raw);
                prop_assert!(decoded.is_ok());
                if let Ok(patch) = decoded {
                    prop_assert_eq!(apply(source, &patch), Ok(target.clone()));
                    prop_assert_eq!(apply(target, &patch), Ok(source.clone()));
                }
            }
        }
    }

    #[test]
    fn create_identical_roms_emits_no_records(rom in vec(any::<u8>(), 0..=127)) {
        let created = create(&rom, &rom);
        prop_assert!(created.is_ok());
        if let Ok(raw) = created {
            prop_assert_eq!(raw.len(), MIN_PATCH_LEN);
            let decoded = decode(&raw);
            prop_assert!(decoded.is_ok());
            if let Ok(patch) = decoded {
                prop_assert_eq!(apply(&rom, &patch), Ok(rom));
            }
        }
    }

    #[test]
    fn create_swap_symmetry_and_involution(
        source in any::<Vec<u8>>(),
        target in any::<Vec<u8>>(),
    ) {
        let fwd_raw = create(&source, &target);
        let rev_raw = create(&target, &source);
        prop_assert!(fwd_raw.is_ok());
        prop_assert!(rev_raw.is_ok());
        if let (Ok(fwd_bytes), Ok(rev_bytes)) = (fwd_raw, rev_raw) {
            let fwd_patch = decode(&fwd_bytes);
            let rev_patch = decode(&rev_bytes);
            prop_assert!(fwd_patch.is_ok());
            prop_assert!(rev_patch.is_ok());
            if let (Ok(fwd), Ok(rev)) = (fwd_patch, rev_patch) {
                for patch in [&fwd, &rev] {
                    let step1 = apply(&source, patch);
                    prop_assert_eq!(&step1, &Ok(target.clone()));
                    if let Ok(out1) = step1 {
                        let step2 = apply(&out1, patch);
                        prop_assert_eq!(&step2, &Ok(source.clone()));
                        if let Ok(out2) = step2 {
                            prop_assert_eq!(apply(&out2, patch), Ok(target.clone()));
                        }
                    }
                }
            }
        }
    }
}
