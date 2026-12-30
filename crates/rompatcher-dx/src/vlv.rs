//! Bijective base-128 variable-length unsigned integer (`vlv`) codec.

use vstd::prelude::*;

verus! {

const CONTINUATION_MASK: u8 = 0x80;

#[cfg(verus_only)]
pub(super) const MAX_VLV_ENCODED_LEN: usize = 10;

const PAYLOAD_MASK: u8 = 0x7F;

/// Errors produced when decoding a `vlv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VlvError {
    /// Decoded value exceeds `u64::MAX`.
    Overflow,
    /// Input ended before a byte with bit 7 set.
    UnexpectedEof,
}

/// Pure specification of `vlv` encoding for any natural number.
pub(super) open spec fn spec_encode_vlv(data: nat) -> Seq<u8>
    decreases data,
{
    let digit = (data % 128) as u8;
    let quot = data / 128;
    if quot == 0 {
        seq![(128 + data % 128) as u8]
    } else {
        seq![digit] + spec_encode_vlv((quot - 1) as nat)
    }
}

/// Decodes a `vlv` from `raw[start..end]`, returning `(value, next_pos)`.
pub(super) fn decode_vlv(raw: &[u8], start: usize, end: usize) -> (result: Result<
    (u64, usize),
    VlvError,
>)
    requires
        start <= end <= raw@.len(),
    ensures
        match result {
            Ok((val, next_pos)) => {
                &&& start < next_pos <= end
                &&& raw@.subrange(start as int, next_pos as int) =~= spec_encode_vlv(val as nat)
                &&& forall|other_val: nat, other_rest: Seq<u8>|
                    #[trigger] (spec_encode_vlv(other_val) + other_rest) =~= raw@.subrange(
                        start as int,
                        end as int,
                    ) ==> other_val == val as nat && other_rest =~= raw@.subrange(
                        next_pos as int,
                        end as int,
                    )
            }
            Err(_) => forall|val: u64, rest: Seq<u8>|
                #[trigger] (spec_encode_vlv(val as nat) + rest) != raw@.subrange(
                    start as int,
                    end as int,
                ),
        },
{
    let mut pos = start;
    let mut value: u64 = 0;
    let mut shift: u64 = 1;

    while pos < end
        invariant
            start <= pos <= end <= raw@.len(),
            shift >= 1,
            forall|rem: nat|
                #[trigger] spec_encode_vlv((value as nat) + rem * (shift as nat))
                    =~= raw@.subrange(start as int, pos as int) + spec_encode_vlv(rem),
            forall|v: nat, rest: Seq<u8>|
                #[trigger] (spec_encode_vlv(v) + rest) =~= raw@.subrange(start as int, end as int)
                    ==> exists|rem: nat|
                    v == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(rem))
                        + rest =~= raw@.subrange(pos as int, end as int),
        decreases end - pos,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves pos < end <= raw.len()"
        )]
        let byte = raw[pos];
        let digit_byte = byte & PAYLOAD_MASK;
        let digit = u64::from(digit_byte);

        let Some(term) = digit.checked_mul(shift) else {
            proof {
                lemma_decode_term_overflow(raw@, start, pos, end, value, shift, byte, digit);
            }
            return Err(VlvError::Overflow);
        };
        let Some(next_value) = value.checked_add(term) else {
            proof {
                lemma_decode_term_overflow(raw@, start, pos, end, value, shift, byte, digit);
            }
            return Err(VlvError::Overflow);
        };
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves pos < end <= raw.len() <= usize::MAX"
        )]
        let next_pos = pos + 1;

        if (byte & CONTINUATION_MASK) != 0 {
            proof {
                lemma_decode_terminate(
                    raw@,
                    start,
                    pos,
                    next_pos,
                    end,
                    value,
                    shift,
                    byte,
                    digit,
                    next_value,
                );
            }
            return Ok((next_value, next_pos));
        }

        let Some(next_shift) = shift.checked_mul(128) else {
            proof {
                lemma_decode_continue_overflow(raw@, start, pos, end, value, shift, byte, digit);
            }
            return Err(VlvError::Overflow);
        };
        let Some(shifted_value) = next_value.checked_add(next_shift) else {
            proof {
                lemma_decode_continue_overflow(raw@, start, pos, end, value, shift, byte, digit);
            }
            return Err(VlvError::Overflow);
        };

        proof {
            lemma_decode_step(
                raw@,
                start,
                pos,
                next_pos,
                end,
                value,
                shift,
                byte,
                digit,
                term,
                next_value,
                next_shift,
                shifted_value,
            );
        }

        pos = next_pos;
        value = shifted_value;
        shift = next_shift;
    }

    proof {
        lemma_decode_eof(raw@, start, pos, end, value, shift);
    }
    Err(VlvError::UnexpectedEof)
}

/// Appends the `vlv` encoding of `value` to `out`.
pub(super) fn encode_vlv(value: u64, out: &mut Vec<u8>)
    ensures
        final(out)@ =~= old(out)@ + spec_encode_vlv(value as nat),
{
    let ghost initial = out@;
    let mut data = value;
    loop
        invariant
            initial == old(out)@,
            out@.len() >= initial.len(),
            out@.take(initial.len() as int) =~= initial,
            initial + spec_encode_vlv(value as nat) =~= out@ + spec_encode_vlv(data as nat),
        decreases data,
    {
        proof {
            lemma_u64_div_mod_128(data);
        }
        #[expect(
            clippy::as_conversions,
            reason = "masked with 0x7F so value fits in u8"
        )]
        let digit = (data & 0x7F_u64) as u8;
        let quot = data >> 7_u64;
        if quot == 0 {
            out.push(CONTINUATION_MASK | digit);
            proof {
                assert(spec_encode_vlv(data as nat) =~= seq![CONTINUATION_MASK | digit]);
            }
            return;
        }
        out.push(digit);
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves quot > 0"
        )]
        {
            data = quot - 1;
        }
    }
}

proof fn lemma_byte_split(byte: u8)
    ensures
        (byte & PAYLOAD_MASK) < 128,
        (byte & CONTINUATION_MASK) != 0 <==> byte >= 128,
        (byte & CONTINUATION_MASK) != 0 ==> byte == (128 + (byte & PAYLOAD_MASK)) as u8,
        (byte & CONTINUATION_MASK) == 0 ==> byte == (byte & PAYLOAD_MASK),
{
    assert((byte & 0x7F_u8) < 128) by (bit_vector);
    assert(((byte & 0x80_u8) != 0) <==> (byte >= 128)) by (bit_vector);
    assert(((byte & 0x80_u8) != 0) ==> (byte == (128 + (byte & 0x7F_u8)) as u8)) by (bit_vector);
    assert(((byte & 0x80_u8) == 0) ==> (byte == (byte & 0x7F_u8))) by (bit_vector);
}

proof fn lemma_decode_continue_overflow(
    raw: Seq<u8>,
    start: usize,
    pos: usize,
    end: usize,
    value: u64,
    shift: u64,
    byte: u8,
    digit: u64,
)
    requires
        start <= pos < end <= raw.len(),
        shift >= 1,
        byte == raw[pos as int],
        digit == (byte & PAYLOAD_MASK) as u64,
        (byte & CONTINUATION_MASK) == 0,
        (value as nat) + (digit as nat) * (shift as nat) + 128 * (shift as nat) > u64::MAX,
        forall|v: nat, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(start as int, end as int)
                ==> exists|rem: nat|
                v == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(rem))
                    + rest =~= raw.subrange(pos as int, end as int),
    ensures
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                start as int,
                end as int,
            ),
{
    lemma_byte_split(byte);
    assert forall|v: u64, rest: Seq<u8>|
        #[trigger] (spec_encode_vlv(v as nat) + rest) != raw.subrange(
            start as int,
            end as int,
        ) by {
        if spec_encode_vlv(v as nat) + rest =~= raw.subrange(start as int, end as int) {
            let rem: nat = choose|rem: nat|
                v as nat == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(
                    rem,
                )) + rest =~= raw.subrange(pos as int, end as int);
            let enc = spec_encode_vlv(rem);
            lemma_encode_vlv_len_bounds(rem);
            assert((enc + rest)[0] == enc[0]);
            assert(raw.subrange(pos as int, end as int)[0] == byte);
            assert(enc[0] == byte);
            assert(rem / 128 >= 1 && rem % 128 == digit as nat);
            assert(rem >= (digit as nat) + 128);
            assert(rem * (shift as nat) >= (digit as nat) * (shift as nat) + 128 * (shift as nat)) by (nonlinear_arith)
                requires
                    rem >= (digit as nat) + 128,
                    shift >= 1,
            ;
        }
    };
}

proof fn lemma_decode_eof(
    raw: Seq<u8>,
    start: usize,
    pos: usize,
    end: usize,
    value: u64,
    shift: u64,
)
    requires
        start <= pos == end <= raw.len(),
        forall|v: nat, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(start as int, end as int)
                ==> exists|rem: nat|
                v == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(rem))
                    + rest =~= raw.subrange(pos as int, end as int),
    ensures
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                start as int,
                end as int,
            ),
{
    assert forall|v: u64, rest: Seq<u8>|
        #[trigger] (spec_encode_vlv(v as nat) + rest) != raw.subrange(
            start as int,
            end as int,
        ) by {
        if spec_encode_vlv(v as nat) + rest =~= raw.subrange(start as int, end as int) {
            let rem: nat = choose|rem: nat|
                v as nat == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(
                    rem,
                )) + rest =~= raw.subrange(pos as int, end as int);
            lemma_encode_vlv_len_bounds(rem);
            assert(raw.subrange(pos as int, end as int).len() == 0);
        }
    };
}

proof fn lemma_decode_step(
    raw: Seq<u8>,
    start: usize,
    old_pos: usize,
    next_pos: usize,
    end: usize,
    old_value: u64,
    old_shift: u64,
    byte: u8,
    digit: u64,
    term: u64,
    next_value: u64,
    next_shift: u64,
    shifted_value: u64,
)
    requires
        start <= old_pos < end <= raw.len(),
        next_pos == old_pos + 1,
        old_shift >= 1,
        byte == raw[old_pos as int],
        digit == (byte & PAYLOAD_MASK) as u64,
        (byte & CONTINUATION_MASK) == 0,
        term as nat == (digit as nat) * (old_shift as nat),
        next_value as nat == (old_value as nat) + (term as nat),
        next_shift as nat == 128 * (old_shift as nat),
        shifted_value as nat == (next_value as nat) + (next_shift as nat),
        forall|rem: nat|
            #[trigger] spec_encode_vlv((old_value as nat) + rem * (old_shift as nat))
                =~= raw.subrange(start as int, old_pos as int) + spec_encode_vlv(rem),
        forall|v: nat, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(start as int, end as int)
                ==> exists|rem: nat|
                v == (old_value as nat) + rem * (old_shift as nat) && (#[trigger] spec_encode_vlv(
                    rem,
                )) + rest =~= raw.subrange(old_pos as int, end as int),
    ensures
        forall|rem_next: nat|
            #[trigger] spec_encode_vlv((shifted_value as nat) + rem_next * (next_shift as nat))
                =~= raw.subrange(start as int, next_pos as int) + spec_encode_vlv(rem_next),
        forall|v: nat, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(start as int, end as int)
                ==> exists|rem_next: nat|
                v == (shifted_value as nat) + rem_next * (next_shift as nat)
                    && (#[trigger] spec_encode_vlv(rem_next)) + rest =~= raw.subrange(
                    next_pos as int,
                    end as int,
                ),
{
    lemma_byte_split(byte);
    assert forall|rem_next: nat|
        #[trigger] spec_encode_vlv((shifted_value as nat) + rem_next * (next_shift as nat))
            =~= raw.subrange(start as int, next_pos as int) + spec_encode_vlv(rem_next) by {
        let rem: nat = (digit as nat) + 128 * (rem_next + 1);
        assert((shifted_value as nat) + rem_next * (next_shift as nat) == (old_value as nat)
            + rem * (old_shift as nat)) by (nonlinear_arith)
            requires
                term as nat == (digit as nat) * (old_shift as nat),
                next_value as nat == (old_value as nat) + (term as nat),
                next_shift as nat == 128 * (old_shift as nat),
                shifted_value as nat == (next_value as nat) + (next_shift as nat),
                rem == (digit as nat) + 128 * (rem_next + 1),
        ;
        assert(rem % 128 == digit as nat && rem / 128 == rem_next + 1);
        assert(spec_encode_vlv(rem) =~= seq![byte] + spec_encode_vlv(rem_next));
        assert(spec_encode_vlv((old_value as nat) + rem * (old_shift as nat)) =~= raw.subrange(
            start as int,
            old_pos as int,
        ) + spec_encode_vlv(rem));
        assert(raw.subrange(start as int, old_pos as int) + seq![byte] =~= raw.subrange(
            start as int,
            next_pos as int,
        ));
    };
    assert forall|v: nat, rest: Seq<u8>|
        #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(
            start as int,
            end as int,
        ) implies exists|rem_next: nat|
        v == (shifted_value as nat) + rem_next * (next_shift as nat) && (#[trigger] spec_encode_vlv(
            rem_next,
        )) + rest =~= raw.subrange(next_pos as int, end as int) by {
        let rem: nat = choose|rem: nat|
            v == (old_value as nat) + rem * (old_shift as nat) && (#[trigger] spec_encode_vlv(rem))
                + rest =~= raw.subrange(old_pos as int, end as int);
        let enc = spec_encode_vlv(rem);
        lemma_encode_vlv_len_bounds(rem);
        assert((enc + rest)[0] == enc[0]);
        assert(raw.subrange(old_pos as int, end as int)[0] == byte);
        assert(enc[0] == byte);
        assert(rem / 128 >= 1 && rem % 128 == digit as nat);
        let rem_next: nat = (rem / 128 - 1) as nat;
        assert(rem == (digit as nat) + 128 * (rem_next + 1));
        assert(v == (shifted_value as nat) + rem_next * (next_shift as nat)) by (nonlinear_arith)
            requires
                v == (old_value as nat) + rem * (old_shift as nat),
                term as nat == (digit as nat) * (old_shift as nat),
                next_value as nat == (old_value as nat) + (term as nat),
                next_shift as nat == 128 * (old_shift as nat),
                shifted_value as nat == (next_value as nat) + (next_shift as nat),
                rem == (digit as nat) + 128 * (rem_next + 1),
        ;
        assert((enc + rest).skip(1) =~= spec_encode_vlv(rem_next) + rest);
        assert(raw.subrange(old_pos as int, end as int).skip(1) =~= raw.subrange(
            next_pos as int,
            end as int,
        ));
    };
}

proof fn lemma_decode_term_overflow(
    raw: Seq<u8>,
    start: usize,
    pos: usize,
    end: usize,
    value: u64,
    shift: u64,
    byte: u8,
    digit: u64,
)
    requires
        start <= pos < end <= raw.len(),
        shift >= 1,
        byte == raw[pos as int],
        digit == (byte & PAYLOAD_MASK) as u64,
        (value as nat) + (digit as nat) * (shift as nat) > u64::MAX,
        forall|v: nat, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(v) + rest) =~= raw.subrange(start as int, end as int)
                ==> exists|rem: nat|
                v == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(rem))
                    + rest =~= raw.subrange(pos as int, end as int),
    ensures
        forall|val: u64, rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(val as nat) + rest) != raw.subrange(
                start as int,
                end as int,
            ),
{
    lemma_byte_split(byte);
    assert forall|v: u64, rest: Seq<u8>|
        #[trigger] (spec_encode_vlv(v as nat) + rest) != raw.subrange(
            start as int,
            end as int,
        ) by {
        if spec_encode_vlv(v as nat) + rest =~= raw.subrange(start as int, end as int) {
            let rem: nat = choose|rem: nat|
                v as nat == (value as nat) + rem * (shift as nat) && (#[trigger] spec_encode_vlv(
                    rem,
                )) + rest =~= raw.subrange(pos as int, end as int);
            let enc = spec_encode_vlv(rem);
            lemma_encode_vlv_len_bounds(rem);
            assert((enc + rest)[0] == enc[0]);
            assert(raw.subrange(pos as int, end as int)[0] == byte);
            assert(enc[0] == byte);
            assert(rem >= digit as nat);
            assert(rem * (shift as nat) >= (digit as nat) * (shift as nat)) by (nonlinear_arith)
                requires
                    rem >= digit as nat,
                    shift >= 1,
            ;
        }
    };
}

proof fn lemma_decode_terminate(
    raw: Seq<u8>,
    start: usize,
    pos: usize,
    next_pos: usize,
    end: usize,
    value: u64,
    shift: u64,
    byte: u8,
    digit: u64,
    next_value: u64,
)
    requires
        start <= pos < end <= raw.len(),
        next_pos == pos + 1,
        byte == raw[pos as int],
        digit == (byte & PAYLOAD_MASK) as u64,
        (byte & CONTINUATION_MASK) != 0,
        next_value as nat == (value as nat) + (digit as nat) * (shift as nat),
        forall|rem: nat|
            #[trigger] spec_encode_vlv((value as nat) + rem * (shift as nat)) =~= raw.subrange(
                start as int,
                pos as int,
            ) + spec_encode_vlv(rem),
    ensures
        raw.subrange(start as int, next_pos as int) =~= spec_encode_vlv(next_value as nat),
        forall|other_val: nat, other_rest: Seq<u8>|
            #[trigger] (spec_encode_vlv(other_val) + other_rest) =~= raw.subrange(
                start as int,
                end as int,
            ) ==> other_val == next_value as nat && other_rest =~= raw.subrange(
                next_pos as int,
                end as int,
            ),
{
    lemma_byte_split(byte);
    assert(spec_encode_vlv(digit as nat) =~= seq![byte]);
    assert(spec_encode_vlv((value as nat) + (digit as nat) * (shift as nat)) =~= raw.subrange(
        start as int,
        pos as int,
    ) + seq![byte]);
    assert(raw.subrange(start as int, pos as int) + seq![byte] =~= raw.subrange(
        start as int,
        next_pos as int,
    ));
    assert forall|other_val: nat, other_rest: Seq<u8>|
        #[trigger] (spec_encode_vlv(other_val) + other_rest) =~= raw.subrange(
            start as int,
            end as int,
        ) implies other_val == next_value as nat && other_rest =~= raw.subrange(
        next_pos as int,
        end as int,
    ) by {
        assert(spec_encode_vlv(next_value as nat) + raw.subrange(next_pos as int, end as int)
            =~= raw.subrange(start as int, end as int));
        lemma_encode_vlv_prefix_unique(
            other_val,
            other_rest,
            next_value as nat,
            raw.subrange(next_pos as int, end as int),
        );
    };
}

/// Proves length bounds for `spec_encode_vlv`.
pub(super) proof fn lemma_encode_vlv_len_bounds(data: nat)
    ensures
        1 <= spec_encode_vlv(data).len(),
        spec_encode_vlv(data).len() <= data + 1,
        data <= u64::MAX ==> spec_encode_vlv(data).len() <= MAX_VLV_ENCODED_LEN,
    decreases data,
{
    let quot = data / 128;
    if quot > 0 {
        lemma_encode_vlv_len_bounds((quot - 1) as nat);
        if data <= u64::MAX {
            assert(pow128(10) > u64::MAX) by (compute);
            lemma_encode_vlv_len_pow(data, 10);
        }
    }
}

proof fn lemma_encode_vlv_len_pow(data: nat, max_bytes: nat)
    requires
        max_bytes >= 1,
        data < pow128(max_bytes),
    ensures
        spec_encode_vlv(data).len() <= max_bytes,
    decreases max_bytes,
{
    let quot = data / 128;
    if quot > 0 {
        assert(max_bytes >= 2) by {
            if max_bytes == 1 {
                assert(pow128(1) == 128) by (compute);
            }
        };
        assert(pow128(max_bytes) == 128 * pow128((max_bytes - 1) as nat));
        assert(quot - 1 < pow128((max_bytes - 1) as nat));
        lemma_encode_vlv_len_pow((quot - 1) as nat, (max_bytes - 1) as nat);
    }
}

/// Proves that `spec_encode_vlv` is prefix-free and injective.
pub(super) proof fn lemma_encode_vlv_prefix_unique(
    a: nat,
    rest_a: Seq<u8>,
    b: nat,
    rest_b: Seq<u8>,
)
    requires
        spec_encode_vlv(a) + rest_a =~= spec_encode_vlv(b) + rest_b,
    ensures
        a == b,
        rest_a =~= rest_b,
    decreases a,
{
    let enc_a = spec_encode_vlv(a);
    let enc_b = spec_encode_vlv(b);
    assert(enc_a[0] == (enc_a + rest_a)[0]);
    assert(enc_b[0] == (enc_b + rest_b)[0]);
    let quot_a = a / 128;
    let quot_b = b / 128;
    if quot_a == 0 {
        assert(enc_a[0] >= 128);
        assert(quot_b == 0);
        assert(a == b);
        assert(enc_a.len() == 1 && enc_b.len() == 1);
        assert((enc_a + rest_a).skip(1) =~= rest_a);
        assert((enc_b + rest_b).skip(1) =~= rest_b);
    } else {
        assert(enc_a[0] < 128);
        assert(quot_b > 0);
        assert(a % 128 == b % 128);
        assert((enc_a + rest_a).skip(1) =~= spec_encode_vlv((quot_a - 1) as nat) + rest_a);
        assert((enc_b + rest_b).skip(1) =~= spec_encode_vlv((quot_b - 1) as nat) + rest_b);
        lemma_encode_vlv_prefix_unique((quot_a - 1) as nat, rest_a, (quot_b - 1) as nat, rest_b);
    }
}

proof fn lemma_u64_div_mod_128(data: u64)
    ensures
        (data & 0x7F_u64) == data % 128,
        (data >> 7_u64) == data / 128,
        (0x80_u8 | ((data & 0x7F_u64) as u8)) == (128 + (data % 128)) as u8,
{
    assert((data & 0x7F_u64) == data % 128) by (bit_vector);
    assert((data >> 7_u64) == data / 128) by (bit_vector);
    assert((0x80_u8 | ((data & 0x7F_u64) as u8)) == (128 + (data % 128)) as u8) by (bit_vector);
}

spec fn pow128(exp: nat) -> nat
    decreases exp,
{
    if exp == 0 {
        1
    } else {
        128 * pow128((exp - 1) as nat)
    }
}

/// Returns the encoded `vlv` byte length of `value` without allocating.
#[must_use]
pub(super) const fn vlv_encoded_len(value: u64) -> (len: usize)
    ensures
        len == spec_encode_vlv(value as nat).len(),
        1 <= len <= MAX_VLV_ENCODED_LEN,
{
    proof {
        lemma_encode_vlv_len_bounds(value as nat);
    }
    let mut data = value;
    let mut len: usize = 0;
    loop
        invariant
            len + spec_encode_vlv(data as nat).len() == spec_encode_vlv(value as nat).len(),
            spec_encode_vlv(value as nat).len() <= MAX_VLV_ENCODED_LEN,
        decreases data,
    {
        proof {
            lemma_u64_div_mod_128(data);
            lemma_encode_vlv_len_bounds(data as nat);
        }
        let quot = data >> 7_u64;
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves len < MAX_VLV_ENCODED_LEN == 10"
        )]
        {
            len += 1;
        }
        if quot == 0 {
            return len;
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves quot > 0"
        )]
        {
            data = quot - 1;
        }
    }
}

}
