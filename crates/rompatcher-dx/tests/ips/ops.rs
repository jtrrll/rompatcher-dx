use proptest::collection::vec;
use proptest::prelude::*;

use rompatcher_dx::ips::*;

#[test]
fn apply_overlapping_out_of_order_and_gap_records() {
    let raw = [
        b"PATCH".as_slice(),
        &[0x00, 0x00, 0x05, 0x00, 0x02, 0xAA, 0xBB],
        &[0x00, 0x00, 0x01, 0x00, 0x01, 0xCC],
        &[0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x03, 0xDD],
        b"EOF".as_slice(),
    ]
    .concat();
    let patch = decode(&raw);
    assert!(patch.is_ok());
    if let Ok(decoded) = patch {
        assert_eq!(
            apply(&[0x01, 0x02], &decoded),
            Ok(vec![0x01, 0xCC, 0x00, 0xDD, 0xDD, 0xDD, 0xBB])
        );
    }
}

#[test]
fn apply_record_extending_past_truncate_is_clipped() {
    let raw = [
        b"PATCH".as_slice(),
        &[0x00, 0x00, 0x01, 0x00, 0x04, 0xAA, 0xBB, 0xCC, 0xDD],
        b"EOF".as_slice(),
        &[0x00, 0x00, 0x03],
    ]
    .concat();
    let patch = decode(&raw);
    assert!(patch.is_ok());
    if let Ok(decoded) = patch {
        assert_eq!(apply(&[0x01, 0x02], &decoded), Ok(vec![0x01, 0xAA, 0xBB]));
    }
}

#[test]
fn apply_truncate_does_not_pad_upward() {
    let raw = b"PATCHEOF\x00\x00\x0A";
    let patch = decode(raw);
    assert!(patch.is_ok());
    if let Ok(decoded) = patch {
        assert_eq!(
            apply(&[0x01, 0x02, 0x03], &decoded),
            Ok(vec![0x01, 0x02, 0x03])
        );
    }
}

#[test]
fn apply_truncate_zero_yields_empty() {
    let raw = [
        b"PATCH".as_slice(),
        &[0x00, 0x00, 0x02, 0x00, 0x01, 0xFF],
        b"EOF".as_slice(),
        &[0x00, 0x00, 0x00],
    ]
    .concat();
    let patch = decode(&raw);
    assert!(patch.is_ok());
    if let Ok(decoded) = patch {
        assert_eq!(
            apply(&[0x01, 0x02, 0x03, 0x04, 0x05], &decoded),
            Ok(Vec::new())
        );
    }
}

#[test]
fn create_accepts_large_roms_with_matching_high_tail() {
    let source = vec![0x11_u8; 0x101_0005];
    let mut target = source.clone();
    if let Some(first) = target.first_mut() {
        *first = 0x22;
    }

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

#[test]
fn create_allows_shrinking_to_max_offset() {
    let source = vec![0_u8; 0x100_0000];
    let target = vec![0_u8; 0xFF_FFFF];

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

#[test]
fn create_avoids_eof_offset_sentinel() {
    let source = vec![0_u8; 0x45_4F50];
    let mut target = source.clone();
    if let Some(slot) = target.get_mut(0x45_4F46..0x45_4F50) {
        slot.fill(0xAA);
    }

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        assert!(!has_eof_offset_record(&raw));
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

#[test]
fn create_bridges_short_unchanged_gaps() {
    let source = vec![0_u8; 10];
    let mut target = source.clone();
    if let Some(first) = target.get_mut(0) {
        *first = 0xAA;
    }
    if let Some(fifth) = target.get_mut(4) {
        *fifth = 0xBB;
    }

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        assert_eq!(raw.len(), 18);
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

#[test]
fn create_chunks_diffs_larger_than_max_record_len() {
    let source = vec![0_u8; 70_000];
    let target: Vec<u8> = (0_usize..70_000)
        .map(|idx| u8::try_from((idx % 251).saturating_add(1)).unwrap_or(1))
        .collect();

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

#[test]
fn create_rejects_growing_past_max_end() {
    let source = vec![0_u8; 0x100_FFFE];
    let target = vec![0_u8; 0x100_FFFF];
    assert_eq!(create(&source, &target).ok(), None);
}

#[test]
fn create_rejects_high_offset_mismatch() {
    let source = vec![0_u8; 0x100_FFFF];
    let mut target = source.clone();
    if let Some(last) = target.last_mut() {
        *last = 0xFF;
    }
    assert_eq!(create(&source, &target).ok(), None);
}

#[test]
fn create_rejects_shrinking_past_max_offset() {
    let source = vec![0_u8; 0x100_0001];
    let target = vec![0_u8; 0x100_0000];
    assert_eq!(create(&source, &target).ok(), None);
}

#[test]
fn create_writes_into_high_tail_up_to_max_end() {
    let source = Vec::new();
    let target = vec![0_u8; 0x100_FFFE];

    let created = create(&source, &target);
    assert!(created.is_ok());
    if let Ok(raw) = created {
        let decoded = decode(&raw);
        assert!(decoded.is_ok());
        if let Ok(patch) = decoded {
            assert_eq!(apply(&source, &patch), Ok(target));
        }
    }
}

proptest! {
    #[test]
    fn create_apply_round_trip(
        source in any::<Vec<u8>>(),
        target in any::<Vec<u8>>(),
    ) {
        let created = create(&source, &target);
        prop_assert!(created.is_ok());
        if let Ok(raw) = created {
            let decoded = decode(&raw);
            prop_assert!(decoded.is_ok());
            if let Ok(patch) = decoded {
                prop_assert_eq!(apply(&source, &patch), Ok(target));
            }
        }
    }

    #[test]
    fn create_compresses_repeated_byte_runs(
        prefix in vec(any::<u8>(), 0..=32),
        run_byte in any::<u8>(),
        run_len in 14_usize..=128,
        suffix in vec(any::<u8>(), 0..=32),
    ) {
        let mut target = Vec::with_capacity(
            prefix
                .len()
                .saturating_add(run_len)
                .saturating_add(suffix.len()),
        );
        target.extend_from_slice(&prefix);
        target.resize(target.len().saturating_add(run_len), run_byte);
        target.extend_from_slice(&suffix);

        let source: Vec<u8> = target.iter().map(|&byte| byte.wrapping_add(1)).collect();
        let created = create(&source, &target);
        prop_assert!(created.is_ok());
        if let Ok(raw) = created {
            prop_assert!(raw.len() < regular_only_encoded_len(&source, &target));
        }
    }

    #[test]
    fn create_is_no_larger_than_regular_only(
        source in rom_with_runs_strategy(),
        target in rom_with_runs_strategy(),
    ) {
        let created = create(&source, &target);
        prop_assert!(created.is_ok());
        if let Ok(raw) = created {
            prop_assert!(raw.len() <= regular_only_encoded_len(&source, &target));
        }
    }
}

fn has_eof_offset_record(raw: &[u8]) -> bool {
    let Some(mut rest) = raw.strip_prefix(b"PATCH") else {
        return false;
    };
    while let Some((&offset, after_offset)) = rest.split_first_chunk::<3>() {
        if offset == *b"EOF" {
            if after_offset.is_empty() || after_offset.len() == 3 {
                return false;
            }
            return true;
        }
        let Some((&size_bytes, after_size)) = after_offset.split_first_chunk::<2>() else {
            return false;
        };
        let size = u16::from_be_bytes(size_bytes);
        let skip = if size == 0 { 3 } else { usize::from(size) };
        let Some((_, tail)) = after_size.split_at_checked(skip) else {
            return false;
        };
        rest = tail;
    }
    false
}

fn regular_only_encoded_len(source: &[u8], target: &[u8]) -> usize {
    let mut total = b"PATCH".len().saturating_add(b"EOF".len());
    if target.len() < source.len() {
        total = total.saturating_add(3);
    }

    let mut cursor = 0_usize;
    while cursor < target.len() {
        let differs = |idx: usize| -> bool {
            let Some(&target_byte) = target.get(idx) else {
                return false;
            };
            match source.get(idx) {
                Some(&source_byte) => source_byte != target_byte,
                None => target_byte != 0 || idx.saturating_add(1) == target.len(),
            }
        };
        if !differs(cursor) {
            cursor = cursor.saturating_add(1);
            continue;
        }
        let run_start = cursor;
        while cursor < target.len() && differs(cursor) {
            cursor = cursor.saturating_add(1);
        }
        total = total
            .saturating_add(5)
            .saturating_add(cursor.saturating_sub(run_start));
    }

    total
}

fn rom_with_runs_strategy() -> impl Strategy<Value = Vec<u8>> {
    let segment = prop_oneof![
        vec(any::<u8>(), 1..=16),
        (any::<u8>(), 4_usize..=40).prop_map(|(byte, len)| vec![byte; len]),
    ];
    vec(segment, 0..=8).prop_map(|segments| segments.concat())
}
