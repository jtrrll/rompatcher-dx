//! CRC-32/ISO-HDLC (IEEE 802.3) checksum.

use vstd::prelude::*;

verus! {

const CRC32_FINAL_XOR: u32 = 0xFFFF_FFFF;

const CRC32_INIT: u32 = 0xFFFF_FFFF;

const CRC32_POLY: u32 = 0xEDB8_8320;

const SLICE_WIDTH: usize = 8;

exec const CRC32_TABLES: [[u32; 256]; 8]
    ensures
        forall|k: int, b: u8|
            0 <= k < 8 ==> #[trigger] CRC32_TABLES[k][b as int] == spec_crc32_zero_bytes(
                spec_crc32_byte(0_u32, b),
                k as nat,
            ),
{
    build_crc32_tables()
}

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

spec fn spec_crc32_zero_bytes(crc: u32, count: nat) -> u32
    decreases count,
{
    if count == 0 {
        crc
    } else {
        spec_crc32_byte(spec_crc32_zero_bytes(crc, (count - 1) as nat), 0_u8)
    }
}

const fn build_base_table() -> (table: [u32; 256])
    ensures
        forall|b: u8| #[trigger] table[b as int] == spec_crc32_byte(0_u32, b),
{
    let mut table = [0_u32; 256];
    let mut idx: usize = 0;
    while idx < 256
        invariant
            idx <= 256,
            forall|j: int| 0 <= j < idx ==> #[trigger] table[j] == spec_crc32_byte(0_u32, j as u8),
        decreases 256 - idx,
    {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "Verus proves idx < 256 so idx fits in u8"
        )]
        let byte = idx as u8;
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < 256 == table.len()"
        )]
        {
            table[idx] = crc32_table_entry(byte);
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < 256"
        )]
        {
            idx += 1;
        }
    }
    table
}

const fn build_crc32_tables() -> (tables: [[u32; 256]; 8])
    ensures
        forall|k: int, b: u8|
            0 <= k < 8 ==> #[trigger] tables[k][b as int] == spec_crc32_zero_bytes(
                spec_crc32_byte(0_u32, b),
                k as nat,
            ),
{
    let base = build_base_table();
    let mut tables = [[0_u32; 256]; 8];
    tables[0] = base;

    let mut slice_idx: usize = 1;
    while slice_idx < SLICE_WIDTH
        invariant
            1 <= slice_idx <= SLICE_WIDTH,
            forall|b: u8| #[trigger] base[b as int] == spec_crc32_byte(0_u32, b),
            forall|k: int, b: u8|
                0 <= k < slice_idx ==> #[trigger] tables[k][b as int] == spec_crc32_zero_bytes(
                    spec_crc32_byte(0_u32, b),
                    k as nat,
                ),
        decreases SLICE_WIDTH - slice_idx,
    {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves 1 <= slice_idx < 8"
        )]
        let prev_idx = slice_idx - 1;
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves prev_idx < 8 == tables.len()"
        )]
        let prev = tables[prev_idx];
        let mut next = [0_u32; 256];

        let mut byte_idx: usize = 0;
        while byte_idx < 256
            invariant
                byte_idx <= 256,
                1 <= slice_idx < SLICE_WIDTH,
                prev_idx == slice_idx - 1,
                forall|b: u8| #[trigger] base[b as int] == spec_crc32_byte(0_u32, b),
                forall|b: u8|
                    #[trigger] prev[b as int] == spec_crc32_zero_bytes(
                        spec_crc32_byte(0_u32, b),
                        prev_idx as nat,
                    ),
                forall|j: int|
                    0 <= j < byte_idx ==> #[trigger] next[j] == spec_crc32_zero_bytes(
                        spec_crc32_byte(0_u32, j as u8),
                        slice_idx as nat,
                    ),
            decreases 256 - byte_idx,
        {
            #[expect(
                clippy::indexing_slicing,
                reason = "Verus proves byte_idx < 256 == prev.len()"
            )]
            let prev_val = prev[byte_idx];
            #[expect(
                clippy::as_conversions,
                reason = "masked to 0xFF so value fits in u8"
            )]
            let low = (prev_val & 0xFF_u32) as u8;
            #[expect(
                clippy::as_conversions,
                reason = "u8 widens losslessly to usize"
            )]
            let low_idx = low as usize;
            proof {
                lemma_crc32_byte_table_split(prev_val, 0_u8);
                assert((prev_val ^ 0_u32) == prev_val) by (bit_vector);
                assert(prev[byte_idx as int] == prev[(byte_idx as u8) as int]);
            }
            #[expect(
                clippy::indexing_slicing,
                reason = "Verus proves byte_idx < 256 and low_idx < 256"
            )]
            {
                next[byte_idx] = (prev_val >> 8_u32) ^ base[low_idx];
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "Verus proves byte_idx < 256"
            )]
            {
                byte_idx += 1;
            }
        }

        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves slice_idx < 8 == tables.len()"
        )]
        {
            tables[slice_idx] = next;
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves slice_idx < 8"
        )]
        {
            slice_idx += 1;
        }
    }
    tables
}

#[must_use]
pub(super) fn crc32(bytes: &[u8]) -> (checksum: u32)
    ensures
        checksum == spec_crc32(bytes@),
{
    let mut crc = CRC32_INIT;
    let mut idx: usize = 0;

    if bytes.len() >= SLICE_WIDTH {
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves bytes.len() >= SLICE_WIDTH == 8"
        )]
        let limit = bytes.len() - SLICE_WIDTH;
        while idx <= limit
            invariant
                idx <= bytes@.len(),
                limit + SLICE_WIDTH == bytes.len(),
                crc == spec_crc32_update(CRC32_INIT, bytes@.take(idx as int)),
            decreases bytes@.len() - idx,
        {
            crc = crc32_step_8(crc, bytes, idx);
            proof {
                lemma_crc32_update_take_8(CRC32_INIT, bytes@, idx as int);
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "Verus proves idx <= bytes.len() - 8"
            )]
            {
                idx += SLICE_WIDTH;
            }
        }
    }

    while idx < bytes.len()
        invariant
            idx <= bytes@.len(),
            crc == spec_crc32_update(CRC32_INIT, bytes@.take(idx as int)),
        decreases bytes@.len() - idx,
    {
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves idx < bytes.len()"
        )]
        let byte = bytes[idx];
        #[expect(
            clippy::as_conversions,
            reason = "masked to 0xFF so value fits in u8"
        )]
        let table_byte = ((crc ^ u32::from(byte)) & 0xFF_u32) as u8;
        let table_idx = usize::from(table_byte);
        proof {
            lemma_crc32_byte_table_split(crc, byte);
            assert(bytes@.take((idx + 1) as int).drop_last() =~= bytes@.take(idx as int));
        }
        #[expect(
            clippy::indexing_slicing,
            reason = "Verus proves table_idx < 256 == CRC32_TABLES[0].len()"
        )]
        {
            crc = (crc >> 8_u32) ^ CRC32_TABLES[0][table_idx];
        }
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "Verus proves idx < bytes.len() <= usize::MAX"
        )]
        {
            idx += 1;
        }
    }
    proof {
        assert(bytes@.take(bytes@.len() as int) =~= bytes@);
    }
    crc ^ CRC32_FINAL_XOR
}

const fn crc32_bit(crc: u32) -> (next: u32)
    ensures
        next == spec_crc32_bit(crc),
{
    if (crc & 1_u32) != 0_u32 {
        (crc >> 1_u32) ^ CRC32_POLY
    } else {
        crc >> 1_u32
    }
}

fn crc32_step_8(crc: u32, bytes: &[u8], idx: usize) -> (next: u32)
    requires
        idx + SLICE_WIDTH <= bytes@.len(),
    ensures
        next == spec_crc32_byte(
            spec_crc32_byte(
                spec_crc32_byte(
                    spec_crc32_byte(
                        spec_crc32_byte(
                            spec_crc32_byte(
                                spec_crc32_byte(
                                    spec_crc32_byte(crc, bytes@[idx as int]),
                                    bytes@[idx + 1],
                                ),
                                bytes@[idx + 2],
                            ),
                            bytes@[idx + 3],
                        ),
                        bytes@[idx + 4],
                    ),
                    bytes@[idx + 5],
                ),
                bytes@[idx + 6],
            ),
            bytes@[idx + 7],
        ),
{
    #[expect(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        reason = "Verus proves idx + 8 <= bytes.len()"
    )]
    let (b0, b1, b2, b3, b4, b5, b6, b7) = (
        bytes[idx],
        bytes[idx + 1],
        bytes[idx + 2],
        bytes[idx + 3],
        bytes[idx + 4],
        bytes[idx + 5],
        bytes[idx + 6],
        bytes[idx + 7],
    );
    let lo = crc ^ (u32::from(b0) | (u32::from(b1) << 8_u32) | (u32::from(b2) << 16_u32) | (
        u32::from(b3) << 24_u32
    ));
    #[expect(
        clippy::as_conversions,
        reason = "each lane is masked to 0xFF so it fits in u8"
    )]
    let (d0, d1, d2, d3) = (
        (lo & 0xFF_u32) as u8,
        ((lo >> 8_u32) & 0xFF_u32) as u8,
        ((lo >> 16_u32) & 0xFF_u32) as u8,
        ((lo >> 24_u32) & 0xFF_u32) as u8,
    );
    proof {
        lemma_crc32_slice8(crc, b0, b1, b2, b3, b4, b5, b6, b7, lo, d0, d1, d2, d3);
    }
    #[expect(
        clippy::indexing_slicing,
        reason = "Verus proves every u8 index < 256 == CRC32_TABLES[k].len()"
    )]
    {
        CRC32_TABLES[7][usize::from(d0)] ^ CRC32_TABLES[6][usize::from(d1)]
            ^ CRC32_TABLES[5][usize::from(d2)] ^ CRC32_TABLES[4][usize::from(d3)]
            ^ CRC32_TABLES[3][usize::from(b4)] ^ CRC32_TABLES[2][usize::from(b5)]
            ^ CRC32_TABLES[1][usize::from(b6)] ^ CRC32_TABLES[0][usize::from(b7)]
    }
}

const fn crc32_table_entry(byte: u8) -> (entry: u32)
    ensures
        entry == spec_crc32_byte(0_u32, byte),
{
    #[expect(
        clippy::as_conversions,
        reason = "u32::from is not const on MSRV 1.85"
    )]
    let c0 = byte as u32;
    let c1 = crc32_bit(c0);
    let c2 = crc32_bit(c1);
    let c3 = crc32_bit(c2);
    let c4 = crc32_bit(c3);
    let c5 = crc32_bit(c4);
    let c6 = crc32_bit(c5);
    let c7 = crc32_bit(c6);
    let entry = crc32_bit(c7);
    proof {
        assert(0_u32 ^ (byte as u32) == byte as u32) by (bit_vector);
    }
    entry
}

proof fn lemma_crc32_byte_linear(a: u32, b: u32, x: u8, y: u8)
    ensures
        spec_crc32_byte(a ^ b, x ^ y) == spec_crc32_byte(a, x) ^ spec_crc32_byte(b, y),
{
    assert(spec_crc32_byte(a ^ b, x ^ y) == spec_crc32_byte(a, x) ^ spec_crc32_byte(b, y))
        by (bit_vector);
}

proof fn lemma_crc32_byte_table_split(crc: u32, byte: u8)
    ensures
        spec_crc32_byte(crc, byte) == (crc >> 8_u32) ^ spec_crc32_byte(
            0_u32,
            ((crc ^ (byte as u32)) & 0xFF_u32) as u8,
        ),
{
    assert(spec_crc32_byte(crc, byte) == (crc >> 8_u32) ^ spec_crc32_byte(
        0_u32,
        ((crc ^ (byte as u32)) & 0xFF_u32) as u8,
    )) by (bit_vector);
}

proof fn lemma_crc32_slice4(crc: u32, b0: u8, b1: u8, b2: u8, b3: u8)
    ensures
        spec_crc32_byte(
            spec_crc32_byte(spec_crc32_byte(spec_crc32_byte(crc, b0), b1), b2),
            b3,
        ) == spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, ((crc ^ (b0 as u32)) & 0xFF_u32) as u8),
            3,
        ) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, (((crc >> 8_u32) ^ (b1 as u32)) & 0xFF_u32) as u8),
            2,
        ) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, (((crc >> 16_u32) ^ (b2 as u32)) & 0xFF_u32) as u8),
            1,
        ) ^ spec_crc32_byte(0_u32, (((crc >> 24_u32) ^ (b3 as u32)) & 0xFF_u32) as u8),
{
    reveal_with_fuel(spec_crc32_zero_bytes, 4);
    let d0 = ((crc ^ (b0 as u32)) & 0xFF_u32) as u8;
    let d1 = (((crc >> 8_u32) ^ (b1 as u32)) & 0xFF_u32) as u8;
    let d2 = (((crc >> 16_u32) ^ (b2 as u32)) & 0xFF_u32) as u8;
    let d3 = (((crc >> 24_u32) ^ (b3 as u32)) & 0xFF_u32) as u8;

    let t0_d0 = spec_crc32_byte(0_u32, d0);
    let t1_d0 = spec_crc32_byte(t0_d0, 0_u8);
    let t2_d0 = spec_crc32_byte(t1_d0, 0_u8);
    let t3_d0 = spec_crc32_byte(t2_d0, 0_u8);

    let t0_d1 = spec_crc32_byte(0_u32, d1);
    let t1_d1 = spec_crc32_byte(t0_d1, 0_u8);
    let t2_d1 = spec_crc32_byte(t1_d1, 0_u8);

    let t0_d2 = spec_crc32_byte(0_u32, d2);
    let t1_d2 = spec_crc32_byte(t0_d2, 0_u8);

    let t0_d3 = spec_crc32_byte(0_u32, d3);

    lemma_crc32_byte_table_split(crc, b0);
    let s1 = spec_crc32_byte(crc, b0);
    assert(s1 == (crc >> 8_u32) ^ t0_d0);

    assert((b1 ^ 0_u8) == b1) by (bit_vector);
    lemma_crc32_byte_linear(crc >> 8_u32, t0_d0, b1, 0_u8);
    lemma_crc32_byte_table_split(crc >> 8_u32, b1);
    assert(((crc >> 8_u32) >> 8_u32) == (crc >> 16_u32)) by (bit_vector);
    let s2 = spec_crc32_byte(s1, b1);
    assert(s2 == ((crc >> 16_u32) ^ t0_d1) ^ t1_d0);

    assert((b2 ^ 0_u8) == b2) by (bit_vector);
    lemma_crc32_byte_linear((crc >> 16_u32) ^ t0_d1, t1_d0, b2, 0_u8);
    lemma_crc32_byte_linear(crc >> 16_u32, t0_d1, b2, 0_u8);
    lemma_crc32_byte_table_split(crc >> 16_u32, b2);
    assert(((crc >> 16_u32) >> 8_u32) == (crc >> 24_u32)) by (bit_vector);
    let s3 = spec_crc32_byte(s2, b2);
    assert(s3 == (((crc >> 24_u32) ^ t0_d2) ^ t1_d1) ^ t2_d0);

    assert((b3 ^ 0_u8) == b3) by (bit_vector);
    lemma_crc32_byte_linear(((crc >> 24_u32) ^ t0_d2) ^ t1_d1, t2_d0, b3, 0_u8);
    lemma_crc32_byte_linear((crc >> 24_u32) ^ t0_d2, t1_d1, b3, 0_u8);
    lemma_crc32_byte_linear(crc >> 24_u32, t0_d2, b3, 0_u8);
    lemma_crc32_byte_table_split(crc >> 24_u32, b3);
    assert(((crc >> 24_u32) >> 8_u32) == 0_u32) by (bit_vector);
    let s4 = spec_crc32_byte(s3, b3);
    assert((0_u32 ^ t0_d3) == t0_d3) by (bit_vector);
    assert((((t0_d3 ^ t1_d2) ^ t2_d1) ^ t3_d0) == (((t3_d0 ^ t2_d1) ^ t1_d2) ^ t0_d3))
        by (bit_vector);
    assert(s4 == (((t3_d0 ^ t2_d1) ^ t1_d2) ^ t0_d3));
}

proof fn lemma_crc32_slice8(
    crc: u32,
    b0: u8,
    b1: u8,
    b2: u8,
    b3: u8,
    b4: u8,
    b5: u8,
    b6: u8,
    b7: u8,
    lo: u32,
    d0: u8,
    d1: u8,
    d2: u8,
    d3: u8,
)
    requires
        lo == crc ^ ((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((b3 as u32)
            << 24_u32)),
        d0 == (lo & 0xFF_u32) as u8,
        d1 == ((lo >> 8_u32) & 0xFF_u32) as u8,
        d2 == ((lo >> 16_u32) & 0xFF_u32) as u8,
        d3 == ((lo >> 24_u32) & 0xFF_u32) as u8,
    ensures
        spec_crc32_byte(
            spec_crc32_byte(
                spec_crc32_byte(
                    spec_crc32_byte(
                        spec_crc32_byte(
                            spec_crc32_byte(
                                spec_crc32_byte(spec_crc32_byte(crc, b0), b1),
                                b2,
                            ),
                            b3,
                        ),
                        b4,
                    ),
                    b5,
                ),
                b6,
            ),
            b7,
        ) == spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d0), 7) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, d1),
            6,
        ) ^ spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d2), 5) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, d3),
            4,
        ) ^ spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b4), 3) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, b5),
            2,
        ) ^ spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b6), 1) ^ spec_crc32_zero_bytes(
            spec_crc32_byte(0_u32, b7),
            0,
        ),
{
    assert(
        d0 == ((crc ^ (b0 as u32)) & 0xFF_u32) as u8 && d1 == (((crc >> 8_u32) ^ (b1 as u32))
            & 0xFF_u32) as u8 && d2 == (((crc >> 16_u32) ^ (b2 as u32)) & 0xFF_u32) as u8 && d3 == (
            ((crc >> 24_u32) ^ (b3 as u32)) & 0xFF_u32
        ) as u8
    ) by (bit_vector)
        requires
            lo == crc ^ ((b0 as u32) | ((b1 as u32) << 8_u32) | ((b2 as u32) << 16_u32) | ((
                b3 as u32
            ) << 24_u32)),
            d0 == (lo & 0xFF_u32) as u8,
            d1 == ((lo >> 8_u32) & 0xFF_u32) as u8,
            d2 == ((lo >> 16_u32) & 0xFF_u32) as u8,
            d3 == ((lo >> 24_u32) & 0xFF_u32) as u8,
    ;

    lemma_crc32_slice4(crc, b0, b1, b2, b3);
    let mid = spec_crc32_byte(
        spec_crc32_byte(spec_crc32_byte(spec_crc32_byte(crc, b0), b1), b2),
        b3,
    );
    let z0 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d0), 3);
    let z1 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d1), 2);
    let z2 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d2), 1);
    let z3 = spec_crc32_byte(0_u32, d3);
    assert(mid == ((z0 ^ z1) ^ z2) ^ z3);

    lemma_crc32_split_4_zero(mid, b4, b5, b6, b7);
    lemma_crc32_zero_bytes_xor(((z0 ^ z1) ^ z2), z3, 4);
    lemma_crc32_zero_bytes_xor(z0 ^ z1, z2, 4);
    lemma_crc32_zero_bytes_xor(z0, z1, 4);
    lemma_crc32_zero_bytes_add(spec_crc32_byte(0_u32, d0), 3, 4);
    lemma_crc32_zero_bytes_add(spec_crc32_byte(0_u32, d1), 2, 4);
    lemma_crc32_zero_bytes_add(spec_crc32_byte(0_u32, d2), 1, 4);
    lemma_crc32_zero_bytes_add(spec_crc32_byte(0_u32, d3), 0, 4);

    lemma_crc32_slice4(0_u32, b4, b5, b6, b7);
    assert(
        ((0_u32 ^ (b4 as u32)) & 0xFF_u32) as u8 == b4 && (((0_u32 >> 8_u32) ^ (b5 as u32))
            & 0xFF_u32) as u8 == b5 && (((0_u32 >> 16_u32) ^ (b6 as u32)) & 0xFF_u32) as u8 == b6
            && (((0_u32 >> 24_u32) ^ (b7 as u32)) & 0xFF_u32) as u8 == b7
    ) by (bit_vector);

    let hi = (((spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d0), 7) ^ spec_crc32_zero_bytes(
        spec_crc32_byte(0_u32, d1),
        6,
    )) ^ spec_crc32_zero_bytes(spec_crc32_byte(0_u32, d2), 5)) ^ spec_crc32_zero_bytes(
        spec_crc32_byte(0_u32, d3),
        4,
    ));
    let tail0 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b4), 3);
    let tail1 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b5), 2);
    let tail2 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b6), 1);
    let tail3 = spec_crc32_zero_bytes(spec_crc32_byte(0_u32, b7), 0);
    assert((hi ^ (((tail0 ^ tail1) ^ tail2) ^ tail3)) == ((((hi ^ tail0) ^ tail1) ^ tail2)
        ^ tail3)) by (bit_vector);
}

proof fn lemma_crc32_split_4_zero(crc: u32, b0: u8, b1: u8, b2: u8, b3: u8)
    ensures
        spec_crc32_byte(
            spec_crc32_byte(spec_crc32_byte(spec_crc32_byte(crc, b0), b1), b2),
            b3,
        ) == spec_crc32_zero_bytes(crc, 4) ^ spec_crc32_byte(
            spec_crc32_byte(spec_crc32_byte(spec_crc32_byte(0_u32, b0), b1), b2),
            b3,
        ),
{
    reveal_with_fuel(spec_crc32_zero_bytes, 5);
    assert((crc ^ 0_u32) == crc && (0_u8 ^ b0) == b0 && (0_u8 ^ b1) == b1 && (0_u8 ^ b2) == b2 && (
        0_u8 ^ b3
    ) == b3) by (bit_vector);
    lemma_crc32_byte_linear(crc, 0_u32, 0_u8, b0);
    let a1 = spec_crc32_byte(crc, 0_u8);
    let c1 = spec_crc32_byte(0_u32, b0);
    lemma_crc32_byte_linear(a1, c1, 0_u8, b1);
    let a2 = spec_crc32_byte(a1, 0_u8);
    let c2 = spec_crc32_byte(c1, b1);
    lemma_crc32_byte_linear(a2, c2, 0_u8, b2);
    let a3 = spec_crc32_byte(a2, 0_u8);
    let c3 = spec_crc32_byte(c2, b2);
    lemma_crc32_byte_linear(a3, c3, 0_u8, b3);
}

proof fn lemma_crc32_update_take_8(init: u32, bytes: Seq<u8>, idx: int)
    requires
        0 <= idx && idx + 8 <= bytes.len(),
    ensures
        spec_crc32_update(init, bytes.take(idx + 8)) == spec_crc32_byte(
            spec_crc32_byte(
                spec_crc32_byte(
                    spec_crc32_byte(
                        spec_crc32_byte(
                            spec_crc32_byte(
                                spec_crc32_byte(
                                    spec_crc32_byte(
                                        spec_crc32_update(init, bytes.take(idx)),
                                        bytes[idx],
                                    ),
                                    bytes[idx + 1],
                                ),
                                bytes[idx + 2],
                            ),
                            bytes[idx + 3],
                        ),
                        bytes[idx + 4],
                    ),
                    bytes[idx + 5],
                ),
                bytes[idx + 6],
            ),
            bytes[idx + 7],
        ),
{
    assert(bytes.take(idx + 8).drop_last() =~= bytes.take(idx + 7));
    assert(bytes.take(idx + 7).drop_last() =~= bytes.take(idx + 6));
    assert(bytes.take(idx + 6).drop_last() =~= bytes.take(idx + 5));
    assert(bytes.take(idx + 5).drop_last() =~= bytes.take(idx + 4));
    assert(bytes.take(idx + 4).drop_last() =~= bytes.take(idx + 3));
    assert(bytes.take(idx + 3).drop_last() =~= bytes.take(idx + 2));
    assert(bytes.take(idx + 2).drop_last() =~= bytes.take(idx + 1));
    assert(bytes.take(idx + 1).drop_last() =~= bytes.take(idx));
}

proof fn lemma_crc32_zero_bytes_add(crc: u32, a: nat, b: nat)
    ensures
        spec_crc32_zero_bytes(spec_crc32_zero_bytes(crc, a), b) == spec_crc32_zero_bytes(
            crc,
            a + b,
        ),
    decreases b,
{
    if b > 0 {
        lemma_crc32_zero_bytes_add(crc, a, (b - 1) as nat);
    }
}

proof fn lemma_crc32_zero_bytes_xor(a: u32, b: u32, count: nat)
    ensures
        spec_crc32_zero_bytes(a ^ b, count) == spec_crc32_zero_bytes(a, count)
            ^ spec_crc32_zero_bytes(b, count),
    decreases count,
{
    if count > 0 {
        lemma_crc32_zero_bytes_xor(a, b, (count - 1) as nat);
        assert((0_u8 ^ 0_u8) == 0_u8) by (bit_vector);
        lemma_crc32_byte_linear(
            spec_crc32_zero_bytes(a, (count - 1) as nat),
            spec_crc32_zero_bytes(b, (count - 1) as nat),
            0_u8,
            0_u8,
        );
    }
}

}
