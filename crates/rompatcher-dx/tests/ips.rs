//! Tests for the IPS patch format.

use vstd as _;

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use rompatcher_dx::ips::*;

    proptest! {
        #[test]
        fn decode_encode_round_trip(bytes in any::<Vec<u8>>()) {
            if let Ok(patch) = decode(&bytes) {
                prop_assert_eq!(encode(&patch), Ok(bytes));
            }
        }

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
    }
}
