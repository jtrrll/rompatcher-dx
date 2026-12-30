//! Bijective base-128 variable-length unsigned integer (`vlv`) codec.

const CONTINUATION_MASK: u8 = 0x80;

const PAYLOAD_MASK: u8 = 0x7F;

/// Errors produced when decoding a `vlv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VlvError {
    /// Decoded value exceeds `u64::MAX`.
    Overflow,
    /// Input ended before a byte with bit 7 set.
    UnexpectedEof,
}

/// Decodes a `vlv` from `raw[start..end]`, returning `(value, next_pos)`.
pub(super) fn decode_vlv(raw: &[u8], start: usize, end: usize) -> Result<(u64, usize), VlvError> {
    let mut pos = start;
    let mut value: u64 = 0;
    let mut shift: u64 = 1;

    while pos < end {
        let Some(&byte) = raw.get(pos) else {
            return Err(VlvError::UnexpectedEof);
        };
        let digit = u64::from(byte & PAYLOAD_MASK);
        let Some(term) = digit.checked_mul(shift) else {
            return Err(VlvError::Overflow);
        };
        let Some(next_value) = value.checked_add(term) else {
            return Err(VlvError::Overflow);
        };
        #[expect(clippy::arithmetic_side_effects, reason = "pos < end <= usize::MAX")]
        let next_pos = pos + 1;

        if (byte & CONTINUATION_MASK) != 0 {
            return Ok((next_value, next_pos));
        }

        let Some(next_shift) = shift.checked_mul(128) else {
            return Err(VlvError::Overflow);
        };
        let Some(shifted_value) = next_value.checked_add(next_shift) else {
            return Err(VlvError::Overflow);
        };

        pos = next_pos;
        value = shifted_value;
        shift = next_shift;
    }

    Err(VlvError::UnexpectedEof)
}

/// Appends the `vlv` encoding of `value` to `out`.
pub(super) fn encode_vlv(value: u64, out: &mut Vec<u8>) {
    let mut data = value;
    loop {
        #[expect(
            clippy::as_conversions,
            reason = "masked with 0x7F so value fits in u8"
        )]
        let digit = (data & 0x7F_u64) as u8;
        let quot = data >> 7_u64;
        if quot == 0 {
            out.push(CONTINUATION_MASK | digit);
            return;
        }
        out.push(digit);
        #[expect(clippy::arithmetic_side_effects, reason = "quot > 0")]
        {
            data = quot - 1;
        }
    }
}

/// Returns the encoded `vlv` byte length of `value` without allocating.
#[must_use]
pub(super) const fn vlv_encoded_len(value: u64) -> usize {
    let mut data = value;
    let mut len: usize = 0;
    loop {
        let quot = data >> 7_u64;
        #[expect(clippy::arithmetic_side_effects, reason = "len <= 10")]
        {
            len += 1;
        }
        if quot == 0 {
            return len;
        }
        #[expect(clippy::arithmetic_side_effects, reason = "quot > 0")]
        {
            data = quot - 1;
        }
    }
}
