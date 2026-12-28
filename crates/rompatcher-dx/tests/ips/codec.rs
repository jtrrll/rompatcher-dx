use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;

use rompatcher_dx::ips::*;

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
    fn decode_rejects_one_or_two_byte_trailer(trailer in vec(any::<u8>(), 1..=2)) {
        let mut raw = b"PATCHEOF".to_vec();
        raw.extend_from_slice(&trailer);
        prop_assert!(decode(&raw).is_err());
    }

    #[test]
    fn decode_rejects_truncated_rle_body(
        offset in offset_bytes_strategy(),
        body in vec(any::<u8>(), 0..=2),
    ) {
        prop_assume!(offset != *b"EOF" || body.len() != 1);
        let mut raw = b"PATCH".to_vec();
        raw.extend_from_slice(&offset);
        raw.extend_from_slice(&[0x00, 0x00]);
        raw.extend_from_slice(&body);
        prop_assert!(decode(&raw).is_err());
    }

    #[test]
    fn decode_rejects_zero_length_rle(offset in offset_bytes_strategy(), value in any::<u8>()) {
        let mut raw = b"PATCH".to_vec();
        raw.extend_from_slice(&offset);
        raw.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, value]);
        raw.extend_from_slice(b"EOF");
        prop_assert!(decode(&raw).is_err());
    }
}

fn offset_bytes_strategy() -> impl Strategy<Value = [u8; 3]> {
    prop_oneof![
        1 => Just(*b"EOF"),
        1 => Just([0x00, 0x00, 0x00]),
        1 => Just([0xFF, 0xFF, 0xFF]),
        7 => any::<[u8; 3]>(),
    ]
}

fn record_bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    let regular =
        (offset_bytes_strategy(), vec(any::<u8>(), 1..=64)).prop_map(|(offset, payload)| {
            let mut bytes =
                Vec::with_capacity(offset.len().saturating_add(2).saturating_add(payload.len()));
            bytes.extend_from_slice(&offset);
            let len = u16::try_from(payload.len()).unwrap_or(u16::MAX);
            bytes.extend_from_slice(&len.to_be_bytes());
            bytes.extend_from_slice(&payload);
            bytes
        });
    let rle = (offset_bytes_strategy(), 1_u16..=u16::MAX, any::<u8>()).prop_map(
        |(offset, size, value)| {
            let mut bytes = Vec::with_capacity(8);
            bytes.extend_from_slice(&offset);
            bytes.extend_from_slice(&[0x00, 0x00]);
            bytes.extend_from_slice(&size.to_be_bytes());
            bytes.push(value);
            bytes
        },
    );
    prop_oneof![regular, rle]
}

fn valid_patch_bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    (
        vec(record_bytes_strategy(), 0..=16),
        option::of(offset_bytes_strategy()),
    )
        .prop_map(|(records, truncate)| {
            let mut bytes = b"PATCH".to_vec();
            for record in records {
                bytes.extend_from_slice(&record);
            }
            bytes.extend_from_slice(b"EOF");
            if let Some(trailer) = truncate {
                bytes.extend_from_slice(&trailer);
            }
            bytes
        })
}
