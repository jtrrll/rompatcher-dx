# VCDIFF Patch Format Specification

- **Format**: VCDIFF (RFC 3284) with xdelta3 extensions
- **File extensions**: `.vcdiff`, `.xdelta`, `.xdelta3`
- **Magic header**: `D6 C3 C4 00`

## 1. Scope and Conventions

This document specifies the VCDIFF binary delta format defined by [RFC 3284][rfc3284] together with the widely deployed [xdelta3][xdelta3-c] extensions (`VCD_APPHEADER`, `VCD_ADLER32`, and secondary-compression section framing): its wire syntax, big-endian base-128 integer encoding, default and custom instruction code tables, address caches, Adler-32 window checksums, codec rules, patch application and creation semantics, and verification properties.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, and MAY are used in their standard RFC 2119 normative sense.

Because existing VCDIFF and xdelta3 implementations disagree on several edge cases (such as varint width and overlong encodings, cross-segment copies, custom code tables, and window checksums), this document defines one canonical behavior and records tool divergences and rationale in [Section 6](#6-ambiguities-and-tool-divergences).

### Primitives and Notation

- **`u8`**: Single 8-bit unsigned byte (`0` to `255`).
- **`u32`**: 4-byte unsigned integer stored in big-endian (most-significant byte first) order: bytes `[b0, b1, b2, b3]` have value `b0 * 2^24 + b1 * 2^16 + b2 * 2^8 + b3` (`0` to `4,294,967,295`).
- **`u64`**: Unsigned integer in `[0, 2^64 - 1]` (`0` to `18,446,744,073,709,551,615`).
- **`varint`**: Canonical big-endian base-128 variable-length unsigned integer encoding a `u64` in 1 to 10 bytes (Section 2.3).
- **`adler32(bytes)`**: Standard Adler-32 checksum (RFC 1950): starting from `s1 = 1` and `s2 = 0`, for each byte `b` in `bytes` update `s1 = (s1 + b) mod 65521` and `s2 = (s2 + s1) mod 65521`, returning `(s2 << 16) | s1` (check value `0x091E01DE` for ASCII `"123456789"`, and `0x00000001` for the empty sequence).

A ROM, application header, section payload, or patch is a finite, zero-indexed sequence of 8-bit bytes. Half-open intervals `[a, b)` contain all indices `i` with `a <= i < b`, and `s[a..b]` denotes the contiguous subsequence of `s` at indices `[a, b)`.

---

## 2. Wire Format

### 2.1 Constants

| Constant | Hex | Decimal | Description |
| --- | --- | --- | --- |
| `MAX_VARINT` | `0xFFFF_FFFF_FFFF_FFFF` | 18,446,744,073,709,551,615 | Largest representable `varint` value (`2^64 - 1`) |
| `CODE_TABLE_LEN` | `0x0600` | 1,536 | Serialized byte length of a 256-entry instruction code table |
| `DEFAULT_S_NEAR` | `0x04` | 4 | Default near-cache slot count |
| `DEFAULT_S_SAME` | `0x03` | 3 | Default same-cache table multiplier (`3 * 256 = 768` slots) |

#### Header Indicator Flags (`Hdr_Indicator`)

| Bit | Mask | Name | Description |
| --- | --- | --- | --- |
| 0 | `0x01` | `VCD_DECOMPRESS` | Header includes a 1-byte secondary compressor ID. |
| 1 | `0x02` | `VCD_CODETABLE` | Header includes an application-defined instruction code table. |
| 2 | `0x04` | `VCD_APPHEADER` | Header includes opaque application data (xdelta3 extension). |
| 3–7 | `0xF8` | Reserved | MUST be `0`. |

#### Window Indicator Flags (`Win_Indicator`)

| Bit | Mask | Name | Description |
| --- | --- | --- | --- |
| 0 | `0x01` | `VCD_SOURCE` | Source segment comes from `source`. Mutually exclusive with `VCD_TARGET`. |
| 1 | `0x02` | `VCD_TARGET` | Source segment comes from previously emitted `target` bytes. Mutually exclusive with `VCD_SOURCE`. |
| 2 | `0x04` | `VCD_ADLER32` | Delta encoding includes a 4-byte big-endian Adler-32 checksum of the target window (xdelta3 extension). |
| 3–7 | `0xF8` | Reserved | MUST be `0`. |

#### Delta Indicator Flags (`Delta_Indicator`)

| Bit | Mask | Name | Description |
| --- | --- | --- | --- |
| 0 | `0x01` | `VCD_DATACOMP` | `data` section is secondary-compressed. |
| 1 | `0x02` | `VCD_INSTCOMP` | `inst` section is secondary-compressed. |
| 2 | `0x04` | `VCD_ADDRCOMP` | `addr` section is secondary-compressed. |
| 3–7 | `0xF8` | Reserved | MUST be `0`. |

### 2.2 File Structure

A VCDIFF file consists of one Header section followed by zero or more contiguous Window sections:

#### Header Section

| Field | Size (bytes) | Presence | Description |
| --- | --- | --- | --- |
| `magic` | 4 | Always | MUST be `D6 C3 C4 00` (ASCII `'V'`, `'C'`, `'D'` with bit 7 set, followed by version `0x00`). |
| `hdr_indicator` | 1 (`u8`) | Always | Bitmask of `VCD_DECOMPRESS`, `VCD_CODETABLE`, `VCD_APPHEADER`; bits 3–7 MUST be `0`. |
| `secondary_compressor_id` | 1 (`u8`) | If `VCD_DECOMPRESS` | Identifies the secondary compressor used for compressed window sections. |
| `code_table_data_len` | 1–10 (`varint`) | If `VCD_CODETABLE` | Byte length of the following code-table block (`>= 2`). |
| `s_near` | 1 (`u8`) | If `VCD_CODETABLE` | Near-cache slot count for the custom code table. |
| `s_same` | 1 (`u8`) | If `VCD_CODETABLE` | Same-cache multiplier for the custom code table (`s_near + s_same <= 254`). |
| `compressed_code_table` | `code_table_data_len - 2` | If `VCD_CODETABLE` | Single delta encoding (Section 2.4, with `delta_indicator == 0` and without `VCD_ADLER32`) of the 1,536-byte custom code table against the default code table. |
| `app_header_len` | 1–10 (`varint`) | If `VCD_APPHEADER` | Byte length of `app_header` (`0` is allowed). |
| `app_header` | `app_header_len` | If `VCD_APPHEADER` | Optional opaque application metadata bytes. |

#### Window Section

| Field | Size (bytes) | Presence | Description |
| --- | --- | --- | --- |
| `win_indicator` | 1 (`u8`) | Always | Bitmask of `VCD_SOURCE`, `VCD_TARGET`, `VCD_ADLER32`; MUST NOT set both `VCD_SOURCE` and `VCD_TARGET`; bits 3–7 MUST be `0`. |
| `source_segment_len` | 1–10 (`varint`) | If `VCD_SOURCE` or `VCD_TARGET` | Byte length `s` of the source segment `S`. |
| `source_segment_pos` | 1–10 (`varint`) | If `VCD_SOURCE` or `VCD_TARGET` | Starting byte offset of `S` in `source` (for `VCD_SOURCE`) or previously emitted `target` (for `VCD_TARGET`). |
| `delta_encoding` | variable | Always | Delta encoding of the target window `T` (Section 2.4). |

When neither `VCD_SOURCE` nor `VCD_TARGET` is set, the window has an empty source segment (`s = 0`).

### 2.3 Variable-Length Integer (`varint`)

VCDIFF encodes unsigned `u64` integers in big-endian base-128, ordered from most-significant 7-bit digit to least-significant:

- Bit 7 (`0x80`) of each byte is the continuation flag: `1` means another byte follows; `0` marks the final byte.
- Bits 0–6 (`0x7F`) of each byte carry a 7-bit payload digit `d`.
- Overlong encodings (a leading byte of `0x80`, representing a redundant leading zero digit) MUST be rejected on decode and MUST NOT be emitted on encode. Every `u64` value in `[0, MAX_VARINT]` therefore has a unique 1-to-10-byte canonical wire representation.

#### Decoding a `varint`

Start with `value = 0` and `first = true`. Repeat:

1. Read the next byte `x` (reject if no bytes remain in the allowed region).
2. If `first` and `x == 0x80`, reject (overlong encoding). Set `first = false`.
3. Compute `value * 128 + (x & 0x7F)` using exact or checked arithmetic (reject if this exceeds `MAX_VARINT`) and assign it to `value`.
4. If `(x & 0x80) == 0`, return `value`.

#### Encoding a `varint`

Given `data` in `[0, MAX_VARINT]`:

1. If `data == 0`, emit `0x00` and stop.
2. Otherwise, express `data` as its minimal non-empty sequence of base-128 digits `[d_0, d_1, ..., d_{k-1}]` with `d_0 != 0` and `0 <= d_i <= 127`.
3. Emit `0x80 | d_i` for each `0 <= i < k - 1`, followed by `d_{k-1}`.

### 2.4 Delta Encoding of a Target Window

A target window's delta encoding has the following layout:

| Field | Size (bytes) | Presence | Description |
| --- | --- | --- | --- |
| `delta_encoding_len` | 1–10 (`varint`) | Always | Exact byte length of all remaining fields in this table (from `target_window_len` through the end of `addr`). |
| `target_window_len` | 1–10 (`varint`) | Always | Reconstructed byte length `t` of the target window `T`. |
| `delta_indicator` | 1 (`u8`) | Always | Bitmask of `VCD_DATACOMP`, `VCD_INSTCOMP`, `VCD_ADDRCOMP`; bits 3–7 MUST be `0`, and bits 0–2 MAY be set only when `VCD_DECOMPRESS` is set in `hdr_indicator`. |
| `data_len` | 1–10 (`varint`) | Always | Wire byte length of the `data` section. |
| `inst_len` | 1–10 (`varint`) | Always | Wire byte length of the `inst` section. |
| `addr_len` | 1–10 (`varint`) | Always | Wire byte length of the `addr` section. |
| `adler32` | 4 (`u32`) | If `VCD_ADLER32` | Big-endian Adler-32 checksum of the reconstructed target window `T`. |
| `data` | `data_len` | Always | Unmatched literal bytes for `ADD` and `RUN` instructions (optionally secondary-compressed). |
| `inst` | `inst_len` | Always | Encoded instruction opcodes and explicit sizes (optionally secondary-compressed). |
| `addr` | `addr_len` | Always | Encoded addresses for `COPY` instructions (optionally secondary-compressed). |

`delta_encoding_len` MUST equal the exact sum of the encoded byte lengths of `target_window_len`, `delta_indicator` (`1`), `data_len`, `inst_len`, `addr_len`, `adler32` (`4` if `VCD_ADLER32`, else `0`), `data`, `inst`, and `addr`.

### 2.5 Delta Instructions and Code Tables

Within a target window `T` (of length `t`) with source segment `S` (of length `s`), instructions operate on the virtual concatenation `U = S || T` of length `s + t`, where `S` occupies addresses `[0, s)` and `T` occupies addresses `[s, s + t)`. There are four instruction type codes:

| Code | Name | Operands | Semantics |
| --- | --- | --- | --- |
| `0` | `NOOP` | none | Performs no action. |
| `1` | `ADD` | `size` (`u64`), `size` bytes from `data` | Copies `size` literal bytes from `data` to `T`. |
| `2` | `RUN` | `size` (`u64`), 1 byte `b` from `data` | Writes `b` repeated `size` times to `T` (still consumes 1 byte from `data` when `size == 0`). |
| `3` | `COPY` | `size` (`u64`), `address` from `addr` (via `mode`) | Copies `size` bytes from `U` starting at `address` into `T`. |

An instruction code table consists of cache parameters `(s_near, s_same)` with `s_near + s_same <= 254` and 256 entries indexed `[0, 255]`. Each entry packs two half-instructions `(inst1, size1, mode1)` and `(inst2, size2, mode2)` of six `u8` fields:

- Every `inst` MUST be in `{0, 1, 2, 3}`.
- If `inst == 0` (`NOOP`), both `size` and `mode` MUST be `0`.
- If `inst` is `1` (`ADD`) or `2` (`RUN`), `mode` MUST be `0`.
- If `inst == 3` (`COPY`), `mode` MUST satisfy `mode < 2 + s_near + s_same`.
- A `size` field of `0` on a non-`NOOP` half-instruction indicates that the actual `u64` instruction size is encoded as a `varint` immediately following in `inst`; a nonzero `size` in `[1, 255]` gives the size directly without reading from `inst`.

#### Default Code Table

The default code table has `s_near = 4`, `s_same = 3` (9 address modes, `[0, 8]`), and 256 entries defined in order by the table below. Range notation `[a, b]` expands inclusively; `0, [a, b]` expands `0` followed by `[a, b]`; when a row has two ranges, the first is the outer loop and the second is the inner loop:

| Row | `inst1` | `size1` | `mode1` | `inst2` | `size2` | `mode2` | Indices |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `RUN` | `0` | `0` | `NOOP` | `0` | `0` | `0` |
| 2 | `ADD` | `0, [1, 17]` | `0` | `NOOP` | `0` | `0` | `[1, 18]` |
| 3 | `COPY` | `0, [4, 18]` | `0` | `NOOP` | `0` | `0` | `[19, 34]` |
| 4 | `COPY` | `0, [4, 18]` | `1` | `NOOP` | `0` | `0` | `[35, 50]` |
| 5 | `COPY` | `0, [4, 18]` | `2` | `NOOP` | `0` | `0` | `[51, 66]` |
| 6 | `COPY` | `0, [4, 18]` | `3` | `NOOP` | `0` | `0` | `[67, 82]` |
| 7 | `COPY` | `0, [4, 18]` | `4` | `NOOP` | `0` | `0` | `[83, 98]` |
| 8 | `COPY` | `0, [4, 18]` | `5` | `NOOP` | `0` | `0` | `[99, 114]` |
| 9 | `COPY` | `0, [4, 18]` | `6` | `NOOP` | `0` | `0` | `[115, 130]` |
| 10 | `COPY` | `0, [4, 18]` | `7` | `NOOP` | `0` | `0` | `[131, 146]` |
| 11 | `COPY` | `0, [4, 18]` | `8` | `NOOP` | `0` | `0` | `[147, 162]` |
| 12 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `0` | `[163, 174]` |
| 13 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `1` | `[175, 186]` |
| 14 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `2` | `[187, 198]` |
| 15 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `3` | `[199, 210]` |
| 16 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `4` | `[211, 222]` |
| 17 | `ADD` | `[1, 4]` | `0` | `COPY` | `[4, 6]` | `5` | `[223, 234]` |
| 18 | `ADD` | `[1, 4]` | `0` | `COPY` | `4` | `6` | `[235, 238]` |
| 19 | `ADD` | `[1, 4]` | `0` | `COPY` | `4` | `7` | `[239, 242]` |
| 20 | `ADD` | `[1, 4]` | `0` | `COPY` | `4` | `8` | `[243, 246]` |
| 21 | `COPY` | `4` | `[0, 8]` | `ADD` | `1` | `0` | `[247, 255]` |

#### Application-Defined Code Tables (`VCD_CODETABLE`)

A 256-entry instruction code table serializes to a 1,536-byte sequence formed by concatenating six 256-byte arrays in order: `inst1[0..256]`, `inst2[0..256]`, `size1[0..256]`, `size2[0..256]`, `mode1[0..256]`, and `mode2[0..256]`.

When `VCD_CODETABLE` is set, `compressed_code_table` is a single Section 2.4 delta encoding (with `delta_indicator == 0` and no `adler32` field) whose `target_window_len` MUST be `1536`. Decoding `compressed_code_table` against source segment `dflt` (the 1,536-byte serialization of the default code table) using the default code table produces the 1,536-byte serialized custom code table, which is unpacked into 256 entries and validated against `(s_near, s_same)` per the entry rules above.

### 2.6 Address Cache and `COPY` Address Modes

At the start of every target window, an address cache with parameters `(s_near, s_same)` is reset:

- `near`: array of `s_near` `u64` entries, all initialized to `0`, with circular index `next_slot = 0`.
- `same`: array of `s_same * 256` `u64` entries, all initialized to `0`.

Given the current position `here = s + output_offset` in `U` and a `COPY` instruction's `mode` (`0 <= mode < 2 + s_near + s_same`), decoding its address consumes from `addr` as follows:

| Mode Range | Name | Consumed from `addr` | Decoded `address` |
| --- | --- | --- | --- |
| `0` | `VCD_SELF` | `a` (`varint`) | `a` |
| `1` | `VCD_HERE` | `d` (`varint`) | `here - d` (reject if `d > here`) |
| `[2, 1 + s_near]` | Near cache | `d` (`varint`) | `near[mode - 2] + d` (reject if sum exceeds `MAX_VARINT`) |
| `[2 + s_near, 1 + s_near + s_same]` | Same cache | `b` (`u8`, 1 raw byte; reject if no bytes remain in `addr`) | `same[(mode - (2 + s_near)) * 256 + b]` |

Immediately after decoding `address` (and verifying `address < here`), the cache is updated:

1. If `s_near > 0`: set `near[next_slot] = address` and `next_slot = (next_slot + 1) mod s_near`.
2. If `s_same > 0`: set `same[address mod (s_same * 256)] = address`.

### 2.7 Secondary Compression (`VCD_DECOMPRESS`)

RFC 3284 defines `VCD_DECOMPRESS` and the 1-byte `secondary_compressor_id` without standardizing specific algorithms. Following [xdelta3][xdelta3-second], three non-IANA compressor IDs exist in practice:

| ID | Name | Cross-Window State |
| --- | --- | --- |
| `1` | DJW static/multi-table Huffman | Stateless per section |
| `2` | LZMA (XZ / LZMA2 stream) | Stateful per section (`data`, `inst`, `addr`) across windows |
| `16` | FGK adaptive Huffman | Stateless per section |

When `VCD_DECOMPRESS` is set, the codec maintains three independent section decoder states (`data`, `inst`, `addr`), each initialized once at the start of the patch via the compressor's `sec_init()` and threaded across windows in order. For any window section whose corresponding bit in `delta_indicator` (`VCD_DATACOMP`, `VCD_INSTCOMP`, `VCD_ADDRCOMP`) is set:

1. The wire section begins with `uncompressed_size` (`varint`), which MUST satisfy `uncompressed_size >= 1`.
2. The remaining bytes of the wire section form `payload`.
3. Invoking `sec_decompress(state, payload, uncompressed_size)` MUST consume all bytes of `payload` and return an updated state `new_state` together with `output` of exact length `uncompressed_size` (otherwise decoding and application reject the patch).

This specification is parameterized over a registry of secondary compressors: implementations MAY support any subset of compressor IDs (including none) and MUST reject patches whose `secondary_compressor_id` is unsupported.

---

## 3. Codec

### 3.1 Abstract Model and Well-Formedness

Abstractly, a decoded VCDIFF patch consists of:

- `secondary_compressor_id`: optional `u8` (present iff `VCD_DECOMPRESS` is set)
- `custom_code_table`: optional `(s_near, s_same, delta)` (present iff `VCD_CODETABLE` is set), where `s_near` and `s_same` are `u8` and `delta` is a `DeltaEncoding`
- `app_header`: optional finite byte sequence (present iff `VCD_APPHEADER` is set)
- `windows`: finite ordered sequence of windows, each consisting of:
  - `source_segment`: one of `None`, `Source(len, pos)`, or `Target(len, pos)` where `len` and `pos` are `u64`
  - `adler32`: optional `u32` (present iff `VCD_ADLER32` is set)
  - `delta`: a `DeltaEncoding`

Each `DeltaEncoding` consists of:

- `target_window_len`: `u64`
- `delta_indicator`: `u8`
- `data`: finite byte sequence
- `inst`: finite byte sequence
- `addr`: finite byte sequence

For any `DeltaEncoding` whose section lengths `len(data)`, `len(inst)`, and `len(addr)` each lie in `[0, MAX_VARINT]`, its exact mathematical encoded length `delta_encoding_len` (with optional `adler32`) is uniquely determined as the sum of the encoded byte lengths of `target_window_len`, `delta_indicator` (`1`), `len(data)`, `len(inst)`, `len(addr)`, `adler32` (`4` if present, `0` otherwise), `data`, `inst`, and `addr`.

Well-formedness of a patch (relative to a secondary codec registry) validates all structural, bounds, and execution invariants that do not depend on `source` bytes:

1. **Header bounds**:
   - If `secondary_compressor_id` is `Some(id)`, `id` MUST be supported by the secondary codec registry.
   - If `app_header` is `Some(bytes)`, `len(bytes) <= MAX_VARINT`.
2. **Code table validity**:
   - If `custom_code_table` is `None`, the active code table is the default code table (`s_near = 4`, `s_same = 3`).
   - If `custom_code_table` is `Some((s_near, s_same, ct_delta))`:
     - `s_near + s_same <= 254`.
     - `ct_delta.delta_indicator == 0` and `ct_delta.target_window_len == 1536`.
     - `len(ct_delta.data)`, `len(ct_delta.inst)`, and `len(ct_delta.addr)` each lie in `[0, MAX_VARINT]`, `delta_encoding_len <= MAX_VARINT`, and `len(encode_varint(delta_encoding_len)) + delta_encoding_len <= MAX_VARINT - 2`.
     - `ct_delta` is a well-formed window delta against source length `s = 1536` using the default code table (rule 4 below), and applying `ct_delta` to `dflt` yields 1,536 bytes unpacking to 256 valid entries per Section 2.5. That table becomes the active code table.
3. **Window-level bounds**: Initialize cumulative `target_pos = 0` and (if `secondary_compressor_id` is `Some(id)`) the three secondary section decoder states via `sec_init()`. For each window in `windows` in order:
   - Let `s = 0` for `None`, or `s = len` for `Source(len, pos)` / `Target(len, pos)`.
   - For `Source(len, pos)`: `pos <= MAX_VARINT - len` MUST hold.
   - For `Target(len, pos)`: `pos <= target_pos` and `len <= target_pos - pos` MUST hold.
   - `s <= MAX_VARINT - target_window_len` MUST hold (so every address in `U = S || T` fits in `u64`).
   - `target_window_len <= MAX_VARINT - target_pos` MUST hold.
   - `delta_indicator & 0xF8 == 0` MUST hold; if `secondary_compressor_id` is `None`, `delta_indicator == 0` MUST hold.
   - `len(delta.data)`, `len(delta.inst)`, and `len(delta.addr)` each lie in `[0, MAX_VARINT]`, and `delta_encoding_len <= MAX_VARINT` MUST hold.
   - The window's `delta` MUST satisfy rule 4 below with source length `s`, the active code table, and the current secondary section states (updating those states for subsequent windows).
   - Advance `target_pos = target_pos + target_window_len`.
4. **Window delta execution validity**: Given source length `s`, `target_window_len = t`, active code table, and secondary section states:
   - For each section whose bit is set in `delta_indicator`, decode `uncompressed_size >= 1` (`varint`), invoke `sec_decompress(state, payload, uncompressed_size)` per Section 2.7 (rejecting on error or if `len(output) != uncompressed_size`), and update that section's state to `new_state`, yielding uncompressed `(data_u, inst_u, addr_u)`.
   - Initialize `output_offset = 0`, `data_pos = 0`, `inst_pos = 0`, `addr_pos = 0`, and reset the address cache `(s_near, s_same)`.
   - While `inst_pos < len(inst_u)`:
     - Read opcode `op = inst_u[inst_pos]` and advance `inst_pos` by `1`.
     - Look up `(inst1, size1, mode1)` and `(inst2, size2, mode2)` in the active code table at `op`.
     - For each non-`NOOP` half-instruction `(kind, table_size, mode)` in order:
       - If `table_size == 0`, decode `size` (`varint`) from `inst_u[inst_pos..len(inst_u)]` and advance `inst_pos`; otherwise `size = table_size`.
       - `size <= t - output_offset` MUST hold.
       - If `kind == ADD`: `size <= len(data_u) - data_pos` MUST hold; advance `data_pos = data_pos + size`.
       - If `kind == RUN`: `data_pos < len(data_u)` MUST hold; advance `data_pos = data_pos + 1`.
       - If `kind == COPY`:
         - Decode `address` from `addr_u[addr_pos..len(addr_u)]` using `here = s + output_offset` and `mode`, advancing `addr_pos`, per Section 2.6.
         - `address < here` MUST hold.
         - If `address < s`: `size <= s - address` MUST hold (copies MUST NOT cross from `S` into `T`).
         - Update the address cache with `address`.
       - Advance `output_offset = output_offset + size`.
   - At `inst_pos == len(inst_u)`: `output_offset == t`, `data_pos == len(data_u)`, and `addr_pos == len(addr_u)` MUST all hold (exact window length and no trailing unused bytes in any section).

Well-formedness does not validate `VCD_SOURCE` offsets against `len(source)` or `adler32` values against reconstructed window bytes (both are checked uniformly during patch application in Section 4.1).

### 3.2 Decoding

A decoder parses an input byte sequence `raw` (relative to a secondary codec registry) as follows. Whenever a step decodes a `varint`, it enforces canonical non-overlong `u64` decoding (Section 2.3) within the current allowed region:

1. **Header magic and indicator**:
   - Reject `raw` if `len(raw) < 5` or `raw[0..4]` is not `D6 C3 C4 00`.
   - Read `hdr_indicator = raw[4]`; reject if `(hdr_indicator & 0xF8) != 0`. Set `pos = 5`.
2. **Optional header fields**:
   - If `VCD_DECOMPRESS` is set: reject if `pos == len(raw)`; read `secondary_compressor_id = raw[pos]`, advance `pos` by `1`, and reject if unsupported.
   - If `VCD_CODETABLE` is set:
     - Decode `code_table_data_len` (`varint`) within `[pos, len(raw))`; reject if `code_table_data_len < 2` or `code_table_data_len > len(raw) - pos`.
     - Read `s_near = raw[pos]` and `s_same = raw[pos + 1]`, advance `pos` by `2`.
     - Parse a single `DeltaEncoding` (without `adler32`) consuming all `code_table_data_len - 2` bytes of `raw[pos .. pos + code_table_data_len - 2]`, advance `pos`, and validate and decode the custom code table per Section 3.1 rule 2.
   - If `VCD_APPHEADER` is set:
     - Decode `app_header_len` (`varint`) within `[pos, len(raw))`; reject if `app_header_len > len(raw) - pos`.
     - Read `app_header = raw[pos .. pos + app_header_len]` and advance `pos` by `app_header_len`.
3. **Window loop**: Initialize `target_pos = 0` and (if `VCD_DECOMPRESS`) the three secondary section states. While `pos < len(raw)`:
   - Read `win_indicator = raw[pos]` and advance `pos` by `1`.
   - Reject if `(win_indicator & 0xF8) != 0` or `(win_indicator & 0x03) == 0x03`.
   - If `VCD_SOURCE` or `VCD_TARGET` is set: decode `source_segment_len` and `source_segment_pos` (`varint`).
   - Parse `DeltaEncoding` (with `has_adler32 = (win_indicator & VCD_ADLER32) != 0`):
     - Decode `delta_encoding_len` (`varint`); reject if `delta_encoding_len > len(raw) - pos`.
     - Let `win_end = pos + delta_encoding_len`; restrict all remaining reads for this window to `[pos, win_end)`.
     - Decode `target_window_len` (`varint`), read `delta_indicator` (`u8`), and decode `data_len`, `inst_len`, and `addr_len` (`varint`).
     - If `has_adler32`: reject if `win_end - pos < 4`; read big-endian `u32` `adler32` and advance `pos` by `4`.
     - Reject if `data_len + inst_len + addr_len` (exact sum) does not equal `win_end - pos` (exact `delta_encoding_len` consistency).
     - Slice `data`, `inst`, and `addr` contiguously from `raw[pos..win_end]` and set `pos = win_end`.
   - Validate all window bounds, secondary decompression, and instruction execution invariants per Section 3.1 rules 3–4, update `target_pos`, and append the window.

Every iteration of Step 3 consumes at least 7 bytes (1-byte `win_indicator`, 1-byte `delta_encoding_len`, 1-byte `target_window_len`, 1-byte `delta_indicator`, and three 1-byte section lengths), so decoding always terminates in finite time. The rejection reasons above are informative; implementations MAY choose their own error types, granularity, and check order as long as every valid input is accepted and every invalid input is rejected.

### 3.3 Encoding

An encoder MUST reject any patch that violates Section 3.1. For a well-formed patch, encoding emits the following bytes in order:

1. The 4-byte magic `D6 C3 C4 00` and the 1-byte `hdr_indicator` derived from the presence of `secondary_compressor_id`, `custom_code_table`, and `app_header`.
2. If `secondary_compressor_id` is `Some(id)`: emit `id` (`u8`).
3. If `custom_code_table` is `Some((s_near, s_same, ct_delta))`: emit `code_table_data_len` (`varint`, equal to `2` plus the encoded byte length of `ct_delta`), `s_near` (`u8`), `s_same` (`u8`), and `ct_delta` encoded per Step 5 (with no `adler32`).
4. If `app_header` is `Some(bytes)`: emit `len(bytes)` (`varint`) followed by `bytes`.
5. For each window in `windows` in order:
   - Emit `win_indicator` (`u8`) derived from `source_segment` and `adler32`.
   - If `source_segment` is `Source(len, pos)` or `Target(len, pos)`: emit `len` and `pos` (`varint`).
   - Emit `delta_encoding_len` (`varint`), `target_window_len` (`varint`), `delta_indicator` (`u8`), `len(data)` (`varint`), `len(inst)` (`varint`), `len(addr)` (`varint`), optional big-endian `u32` `adler32`, and then `data`, `inst`, and `addr` verbatim.

---

## 4. Operations

### 4.1 Applying a Patch

Applying a well-formed decoded patch `patch` to a source ROM `source` is a partial operation that either returns a target ROM `target` or fails:

1. **Initialization**:
   - Let `target` be an empty byte sequence.
   - Reconstruct the active code table (`default` if `patch.custom_code_table` is `None`, or decoded from `patch.custom_code_table`).
   - If `patch.secondary_compressor_id` is `Some(id)`, initialize the three secondary section decoder states (`data`, `inst`, `addr`).
2. **Sequential window execution**: For each window in `patch.windows` in order:
   - **Source segment resolution**:
     - If `None`: let `S` be the empty byte sequence (`s = 0`).
     - If `Source(len, pos)`: reject if `pos > len(source)` or `len > len(source) - pos`; let `S = source[pos .. pos + len]` (`s = len`).
     - If `Target(len, pos)`: let `S = target[pos .. pos + len]` (`s = len`; guaranteed in bounds by Section 3.1).
   - **Section decompression**: Decompress any secondary-compressed sections per Section 2.7 to obtain `(data_u, inst_u, addr_u)`.
   - **Target window reconstruction**: Let `T` be an empty byte sequence and reset the address cache `(s_near, s_same)`. Process every opcode in `inst_u` and each of its non-`NOOP` half-instructions in order:
     - **`ADD(size)`**: consume `size` bytes from `data_u` and append them to `T`.
     - **`RUN(size)`**: consume 1 byte `b` from `data_u` and append `size` copies of `b` to `T`.
     - **`COPY(size, mode)`**: decode `address` from `addr_u` using `here = s + len(T)` and `mode`, and update the address cache (Section 2.6):
       - If `address < s`: append `S[address .. address + size]` to `T`.
       - If `address >= s`: let `src_idx = address - s`; repeat `size` times: read `b = T[src_idx]`, append `b` to `T`, and increment `src_idx` by `1`.
   - **Checksum verification**: If `window.adler32` is `Some(expected)`, reject if `adler32(T) != expected`.
   - Append `T` to `target`.
3. Return `target`.

Because `patch` is well-formed (Section 3.1), once `VCD_SOURCE` bounds are checked in Step 2, every instruction decode, address lookup, and byte copy is guaranteed in bounds without arithmetic overflow, and `len(T) == window.delta.target_window_len` holds automatically.

Because target-window `COPY` (`address >= s`) reads and appends one byte at a time, overlapping copies where `(address - s) + size > len(T)` repeat the pattern `T[address - s .. len(T)]` cleanly, and `address < s + len(T)` guarantees every read accesses an already-written byte.

### 4.2 Creating a Patch

The wire bytes produced when creating a VCDIFF patch from a source ROM `source`, a target ROM `target`, and an optional application header `app_header` are not uniquely determined by the format: patch creators are free to choose window sizes, string-matching algorithms, `VCD_SOURCE` / `VCD_TARGET` windowing strategies, instruction-pairing heuristics, address-mode selection, custom code tables, or secondary compression.

#### Expressibility Condition

A tuple `(source, target, app_header)` is expressible as a well-formed VCDIFF patch whose application to `source` produces `target` and whose header preserves `app_header` if and only if `len(target) <= MAX_VARINT` and (when `app_header` is `Some(bytes)`) `len(bytes) <= MAX_VARINT` (for example, by emitting zero windows when `len(target) == 0`, or partitioning `target` into windows of at most `2^63` bytes encoded with `ADD` instructions so every window's `delta_encoding_len` fits in `u64`).

#### Patch Creator Contract

For any finite byte sequences `source` and `target`, and optional finite byte sequence `app_header`:

1. **Completeness**: Patch creation MUST succeed if and only if `(source, target, app_header)` satisfies the expressibility condition above.
2. **Validity**: Every created patch MUST be accepted by decoding (Section 3.2), and the decoded patch MUST preserve `app_header` verbatim (`None` vs `Some(bytes)`).
3. **Soundness**: Applying every created patch to `source` (Section 4.1) MUST succeed and produce `target`.
4. **Window checksums (SHOULD)**: Patch creation SHOULD emit `VCD_ADLER32` on every target window so mismatched source ROMs are detected during application.
5. **Default code table and uncompressed sections (SHOULD)**: Unless configured otherwise, patch creation SHOULD use the default code table (`VCD_CODETABLE` clear) and uncompressed sections (`VCD_DECOMPRESS` clear) for maximum interoperability across VCDIFF decoders.

---

## 5. Verification Properties

### 5.1 Trusted Specification Core (TCB)

To keep formal verification auditable, a proof of compliance SHOULD formalize only five small definitions as its trusted specification core, parameterized over an abstract secondary codec interface:

1. **Adler-32** (Section 1): the pure RFC 1950 `adler32` function mapping a byte sequence to a `u32`.
2. **Default code table** (Section 2.5): the 256-entry RFC 3284 default instruction code table and its 1,536-byte serialization `dflt`.
3. **Well-formedness** (Section 3.1): whether an abstract patch satisfies the header, code-table, window, address-cache, and instruction execution bounds.
4. **Encoding** (Section 3.3): the pure mapping from a well-formed abstract patch to wire bytes (including `encode_varint`).
5. **Patch application** (Section 4.1): the pure partial mapping from `(source, patch)` to `target`.

Because `VCD_CODETABLE` well-formedness uses `encode_varint` and non-recursive single-window reconstruction against `dflt`, formalizations SHOULD layer `encode_varint` and single-window reconstruction beneath both well-formedness and full patch application.

#### Secondary Compressor Modularity (Outside the TCB)

Secondary compressors are not part of the VCDIFF TCB. The TCB above is parameterized over a registry mapping each supported compressor ID `id` to a pure initial state `sec_init()` and a pure transition function `sec_decompress(state, payload, uncompressed_size) -> Result<(new_state, output)>` (TCB well-formedness and application enforce `len(output) == uncompressed_size`). Any implementation that enables a secondary compressor ID `id` MUST separately formalize and formally verify that compressor's executable decoder (and encoder, if used in creation) against its specification, proving termination, determinism, exact input consumption of `payload`, exact output-length enforcement, and compression/decompression round-trip soundness over any finite sequence of sections starting from `sec_init()`. An implementation that supports no secondary compressors (empty registry, rejecting every `VCD_DECOMPRESS` patch) requires no secondary codec proofs.

Varint decoding, full patch decoding, executable encoding, executable application, and patch creation do not need to be trusted; they are verified directly against the five TCB definitions above.

### 5.2 Proof Obligations

A formally verified implementation claiming compliance with this specification MUST prove the following theorems against the trusted core (for its configured secondary codec registry). For invalid inputs, correctness requires only that the implementation rejects them (returns an error); specific error variants are outside the scope of formal verification.

All executable operations (`decode`, `encode`, `apply`, and `create`) MUST terminate without panic or arithmetic overflow on every finite input (if the abstract patch type can represent ill-formed patches, `apply` MUST reject them safely rather than assuming well-formedness). For in-memory implementations whose byte buffers are bounded by a platform capacity (such as `isize::MAX` in Rust), obligations MAY be conditioned on all required output buffers and (when `VCD_DECOMPRESS` is supported) intermediate decompressed section buffers (`uncompressed_size`) fitting within that capacity, returning an explicit capacity error otherwise.

1. **Varint bijection**:
   - Decoding a `varint` on `raw` succeeds with value `val` and unread suffix `rest` if and only if `0 <= val <= MAX_VARINT` and `raw` is the concatenation of `encode_varint(val)` followed by `rest`.
2. **Decoder soundness and completeness (bijection)**:
   - Executable decoding succeeds with `patch` on `raw` if and only if `patch` is well-formed (for the configured secondary codec registry) and TCB `encode(patch) == raw` (within intermediate buffer capacity when `VCD_DECOMPRESS` is supported).
   - Corollary: decoding rejects every byte sequence with invalid magic/flags, overlong or overflowing varints, mismatched `delta_encoding_len`, invalid custom code tables, out-of-bounds `VCD_TARGET` or `COPY` addresses, cross-segment copies, or unconsumed section bytes, and for every well-formed patch (within buffer capacity), TCB encoding followed by decoding (and vice versa) is an exact round-trip.
3. **Encoder equivalence and rejection**:
   - Executable encoding succeeds with `raw` on `patch` if and only if `patch` is well-formed and `raw` equals TCB `encode(patch)` (within output and intermediate buffer capacity).
4. **Application equivalence**:
   - For any well-formed `patch` and source ROM `source`, executable patch application succeeds with `target` if and only if TCB `apply(source, patch)` succeeds with `target` (within output and intermediate buffer capacity), without arithmetic overflow or out-of-bounds indexing.
5. **Window bounds and length safety**:
   - For any well-formed `patch` and `source` where every `VCD_SOURCE` window satisfies `pos + len <= len(source)`, window reconstruction never overflows arithmetic or indexes out of bounds of `source` or `target`, and each window produces a byte sequence `T` of length `window.delta.target_window_len` prior to any `VCD_ADLER32` check.
6. **Creation soundness**:
   - Whenever creation succeeds with wire bytes `raw` on `(source, target, app_header)`, there exists a well-formed `patch` such that TCB `encode(patch) == raw`, `patch.app_header == app_header`, and TCB `apply(source, patch)` succeeds with `target`.
7. **Creation completeness**:
   - If `(source, target, app_header)` violates the expressibility condition of Section 4.2, creation MUST reject it.
   - If `(source, target, app_header)` satisfies the expressibility condition of Section 4.2, creation MUST succeed (or, for bounded-memory implementations, return an explicit capacity error only when the creator's output cannot fit within platform capacity; implementations SHOULD prove a concrete sufficient bound, such as worst-case `ADD`-only output fitting within capacity, under which success is guaranteed).

---

## 6. Ambiguities and Tool Divergences

VCDIFF was standardized in [RFC 3284][rfc3284] (2002), and [xdelta3][xdelta3-c] (by Joshua MacDonald, a co-author of RFC 3284) became the de facto ROM-patching implementation, introducing `VCD_APPHEADER`, `VCD_ADLER32`, and three secondary compressors. Widely used implementations diverge substantially on integer encoding, extensions, and bounds checks.

### 6.1 Reference Comparison Matrix

| Edge Case | [xdelta3 (`xdelta3-decode.h`)][xdelta3-decode] | [open-vcdiff (`vcdecoder.cc`)][open-vcdiff-dec] | [RomPatcher.js (`RomPatcher.format.vcdiff.js`)][rompatcher-js-vcdiff] | This Specification |
| --- | --- | --- | --- | --- |
| **Varint width and overlong encodings (`0x80 0x00`)** | Checked `u64` (default build); accepts overlong encodings | Signed `i32` (`<= 2^31 - 1`) for sizes and offsets in [`varint_bigendian.cc`][open-vcdiff-varint]; accepts overlong encodings | JS `(num << 7)` wraps at 32 bits; accepts overlong encodings | Checked `u64` (`1`–`10` bytes); reject overlong leading `0x80` and overflow |
| **`VCD_APPHEADER` (`Hdr_Indicator` bit `0x04`)** | Supported (opaque bytes) | Ignores reserved header bits; misparses `app_header` bytes as windows | Skips `app_header_len` bytes | Supported (opaque bytes, preserved in abstract model) |
| **`VCD_ADLER32` checksum** | `Win_Indicator` bit `0x04`; 4-byte raw big-endian `u32` (optional verify via flag) | Only in non-standard version `'S'` (SDCH): bit `0x08`, varint-encoded | Bit `0x04`; 4-byte big-endian `u32` (optional via `validate`; JS falsy bug skips `adler32 == 0`) | Bit `0x04`; 4-byte big-endian `u32`; always enforced when bit is set (including `0`) |
| **`VCD_TARGET` windows** | Returns `XD3_UNIMPLEMENTED` | Supported (configurable) | Supported (no bounds check against prior target bytes) | Supported; bounds enforced in decode (`pos + len <= target_pos`) |
| **`VCD_CODETABLE` (custom code tables)** | Parses length/`s_near`/`s_same`, then returns `XD3_UNIMPLEMENTED` | Diverges from RFC 3284: omits length field, reads `s_near`/`s_same` as varints, embeds full VCDIFF file | Throws if `code_table_data_len != 0` | Full RFC 3284 Section 4.1 & 7 (length, 1-byte `s_near`/`s_same`, single uncompressed Section 2.4 delta against `dflt`) |
| **`VCD_DECOMPRESS` (secondary compressors)** | Compile-time optional: DJW (`1`), LZMA (`2`, stateful XZ/LZMA2), FGK (`16`) | Rejected (not supported) | DJW (`1`) and LZMA (`2`, stateful XZ/LZMA2); rejects others | Parametric codec registry using xdelta3 framing (`uncompressed_size >= 1` + payload); reject unsupported IDs |
| **`COPY` crossing from `S` into `T`** | Rejected (`addr < s && addr + size > s`) | Allowed (splits copy across `S` and `T`) | Unchecked (reads past `S` in source ROM) | Enforced in decode: reject (follows RFC 3284 Section 3 and `xdelta3`) |
| **Unused bytes in `data` or `addr` section** | Rejected after window execution | Rejected in non-interleaved mode (`vcdecoder.cc`); `delta_encoding_len` checked in [`headerparser.cc`][open-vcdiff-hdr] | Ignored | Enforced in decode: `data`, `inst`, and `addr` MUST be consumed completely |
| **Version byte (`Header4 != 0x00`)** | Rejected | Accepts `0x00` and `'S'` (`0x53`, SDCH interleaved/checksum dialect) | Ignored (`parser.seek(4)`) | Reject (only `0x00` is valid) |

### 6.2 Rationale for Design Choices

1. **Reject overlong varints (leading `0x80`)**:
   No standard VCDIFF encoder emits leading `0x80` bytes (see [`xdelta3-internal.h`][xdelta3-internal] and [`varint_bigendian.cc`][open-vcdiff-varint]). Rejecting them makes `varint` and full-patch decoding an exact bijection with encoding and blocks unbounded zero-padding inputs.
2. **Adopt xdelta3's `VCD_APPHEADER` and `VCD_ADLER32` while rejecting SDCH `'S'`**:
   Nearly all `.xdelta` ROM patches are created by `xdelta3` with `VCD_APPHEADER` and `VCD_ADLER32` enabled by default. Supporting both alongside pure RFC 3284 windows provides full ROM-patch compatibility without mixing in Google's separate SDCH HTTP protocol dialect (`Header4 == 'S'`).
3. **Full RFC 3284 `VCD_TARGET` and `VCD_CODETABLE` support**:
   Both are cleanly specified in RFC 3284 and require minimal TCB surface (a single non-recursive uncompressed Section 2.4 delta against `dflt` with `delta_indicator == 0` and no `VCD_ADLER32` for `VCD_CODETABLE`, and a simple `pos + len <= target_pos` check for `VCD_TARGET`).
4. **Enforce cross-segment `COPY` prohibition and exact section consumption (follows RFC 3284 and [xdelta3][xdelta3-decode])**:
   RFC 3284 Section 3 explicitly requires every `COPY` to lie entirely within `S` or entirely within `T`, `xdelta3` enforces both rules, and `open-vcdiff` likewise rejects unconsumed `data`/`addr` bytes in non-interleaved mode. Enforcing all window execution invariants during decoding simplifies `apply` and guarantees deterministic, memory-safe execution.
5. **Parametric, non-TCB secondary compression**:
   Because RFC 3284 leaves secondary compressors unstandardized and xdelta3's codecs (DJW, FGK, and stateful [LZMA2][xdelta3-lzma]) are substantial algorithms in their own right, parameterizing the spec over a verified codec registry covers xdelta3's exact section framing without inflating the VCDIFF TCB.

---

## 7. References

- [RFC 3284 — The VCDIFF Generic Differencing and Compression Data Format][rfc3284]
- [xdelta3 core and constants (`xdelta3/xdelta3.c`)][xdelta3-c]
- [xdelta3 decoder (`xdelta3/xdelta3-decode.h`)][xdelta3-decode]
- [xdelta3 varint and internal helpers (`xdelta3/xdelta3-internal.h`)][xdelta3-internal]
- [xdelta3 secondary compression framing (`xdelta3/xdelta3-second.h`)][xdelta3-second]
- [xdelta3 LZMA secondary codec (`xdelta3/xdelta3-lzma.h`)][xdelta3-lzma]
- [open-vcdiff decoder (`src/vcdecoder.cc`)][open-vcdiff-dec]
- [open-vcdiff header parser (`src/headerparser.cc`)][open-vcdiff-hdr]
- [open-vcdiff varint codec (`src/varint_bigendian.cc`)][open-vcdiff-varint]
- [RomPatcher.js (`RomPatcher.format.vcdiff.js`)][rompatcher-js-vcdiff]

[rfc3284]: https://www.rfc-editor.org/rfc/rfc3284.txt
[xdelta3-c]: https://github.com/jmacd/xdelta/blob/main/xdelta3/xdelta3.c
[xdelta3-decode]: https://github.com/jmacd/xdelta/blob/main/xdelta3/xdelta3-decode.h
[xdelta3-internal]: https://github.com/jmacd/xdelta/blob/main/xdelta3/xdelta3-internal.h
[xdelta3-second]: https://github.com/jmacd/xdelta/blob/main/xdelta3/xdelta3-second.h
[xdelta3-lzma]: https://github.com/jmacd/xdelta/blob/main/xdelta3/xdelta3-lzma.h
[open-vcdiff-dec]: https://github.com/google/open-vcdiff/blob/master/src/vcdecoder.cc
[open-vcdiff-hdr]: https://github.com/google/open-vcdiff/blob/master/src/headerparser.cc
[open-vcdiff-varint]: https://github.com/google/open-vcdiff/blob/master/src/varint_bigendian.cc
[rompatcher-js-vcdiff]: https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.vcdiff.js
