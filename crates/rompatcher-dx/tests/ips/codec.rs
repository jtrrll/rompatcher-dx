use std::error::Error;
use std::fmt::{Debug, Display};
use std::hash::Hash;

use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;

use rompatcher_dx::ips::*;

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
    let mut expected = MAGIC_HEADER.to_vec();
    expected.extend_from_slice(&EOF_MARKER);
    assert_eq!(apply(b"rom", &empty), Ok(b"rom".to_vec()));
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
    fn decode_rejects_one_or_two_byte_trailer(trailer in vec(any::<u8>(), 1..=2)) {
        let mut raw = MAGIC_HEADER.to_vec();
        raw.extend_from_slice(&EOF_MARKER);
        raw.extend_from_slice(&trailer);
        prop_assert!(decode(&raw).is_err());
    }

    #[test]
    fn decode_rejects_truncated_rle_body(
        offset in offset_bytes_strategy(),
        body in vec(any::<u8>(), 0..=2),
    ) {
        prop_assume!(offset != EOF_MARKER || body.len() != 1);
        let mut raw = MAGIC_HEADER.to_vec();
        raw.extend_from_slice(&offset);
        raw.extend_from_slice(&[0x00, 0x00]);
        raw.extend_from_slice(&body);
        prop_assert!(decode(&raw).is_err());
    }

    #[test]
    fn decode_rejects_zero_length_rle(offset in offset_bytes_strategy(), value in any::<u8>()) {
        let mut raw = MAGIC_HEADER.to_vec();
        raw.extend_from_slice(&offset);
        raw.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, value]);
        raw.extend_from_slice(&EOF_MARKER);
        prop_assert!(decode(&raw).is_err());
    }
}

fn offset_bytes_strategy() -> impl Strategy<Value = [u8; 3]> {
    let [_, max_hi, max_mid, max_lo] = MAX_OFFSET.to_be_bytes();
    prop_oneof![
        1 => Just(EOF_MARKER),
        1 => Just([0x00, 0x00, 0x00]),
        1 => Just([max_hi, max_mid, max_lo]),
        7 => any::<[u8; 3]>(),
    ]
}

fn record_bytes_strategy() -> impl Strategy<Value = Vec<u8>> {
    let regular =
        (offset_bytes_strategy(), vec(any::<u8>(), 1..=64)).prop_map(|(offset, payload)| {
            let mut bytes =
                Vec::with_capacity(offset.len().saturating_add(2).saturating_add(payload.len()));
            bytes.extend_from_slice(&offset);
            let len = u16::try_from(payload.len()).unwrap_or(MAX_RECORD_LEN);
            bytes.extend_from_slice(&len.to_be_bytes());
            bytes.extend_from_slice(&payload);
            bytes
        });
    let rle = (offset_bytes_strategy(), 1_u16..=MAX_RECORD_LEN, any::<u8>()).prop_map(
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
            let mut bytes = MAGIC_HEADER.to_vec();
            for record in records {
                bytes.extend_from_slice(&record);
            }
            bytes.extend_from_slice(&EOF_MARKER);
            if let Some(trailer) = truncate {
                bytes.extend_from_slice(&trailer);
            }
            bytes
        })
}
