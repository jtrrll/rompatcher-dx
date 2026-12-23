# UPS Patch Format Specification

- **Format**: Universal Patching System (UPS)
- **File extension**: `.ups`
- **Magic header**: `UPS1` (`55 50 53 31`)

## 1. Scope and Conventions

This document specifies the UPS binary patch format: its wire syntax, variable-length integer encoding, CRC-32 integrity checks, codec rules, bidirectional patch application and creation semantics, and verification properties.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, and MAY are used in their standard RFC 2119 normative sense.

Because existing UPS implementations disagree on several edge cases (such as reverse application, integer widths, record bounds, and checksum enforcement), this document defines one canonical behavior and records tool divergences and rationale in [Section 6](#6-ambiguities-and-tool-divergences).

### Primitives and Notation

- **`u32`**: 4-byte unsigned integer stored in little-endian (least-significant byte first) order: bytes `[b0, b1, b2, b3]` have value `b0 + b1 * 2^8 + b2 * 2^16 + b3 * 2^24` (`0` to `4,294,967,295`).
- **`u64`**: Unsigned integer in `[0, 2^64 - 1]` (`0` to `18,446,744,073,709,551,615`).
- **`vlv`**: Variable-length unsigned integer encoding a `u64` in 1 to 10 bytes (Section 2.3).
- **`crc32(bytes)`**: Standard CRC-32/ISO-HDLC (IEEE 802.3 / PKZIP) checksum of a byte sequence: 32-bit width, polynomial `0x04C11DB7` (reflected `0xEDB88320`), initial value `0xFFFFFFFF`, reflected input and output, final XOR `0xFFFFFFFF` (check value `0xCBF43926` for ASCII `"123456789"`).
- **`pad(bytes, i)`**: `bytes[i]` if `i < len(bytes)`, or `0x00` otherwise.

A ROM or patch is a finite, zero-indexed sequence of 8-bit bytes. Half-open intervals `[a, b)` contain all indices `i` with `a <= i < b`, and `s[a..b]` denotes the contiguous subsequence of `s` at indices `[a, b)`.

---

## 2. Wire Format

### 2.1 Constants

| Constant | Hex | Decimal | Description |
| --- | --- | --- | --- |
| `MAX_VLV` | `0xFFFF_FFFF_FFFF_FFFF` | 18,446,744,073,709,551,615 | Largest representable `vlv` value (`2^64 - 1`) |

### 2.2 File Structure

A UPS file consists of five contiguous sections in order:

| Section | Size (bytes) | Description |
| --- | --- | --- |
| Header | 4 | MUST be `55 50 53 31` (`"UPS1"`). |
| `source_size` | 1–10 (`vlv`) | Byte length of the source ROM. |
| `target_size` | 1–10 (`vlv`) | Byte length of the target ROM. |
| Records | variable | Zero or more XOR records ending at byte index `len(patch) - 12`. |
| Footer | 12 | Three little-endian `u32` checksums: `source_crc32`, `target_crc32`, `patch_crc32`. |

### 2.3 Variable-Length Integer (`vlv`)

UPS uses the same bijective base-128 variable-length encoding as BPS, ordered from least-significant 7-bit digit to most-significant:

- Bit 7 (`0x80`) of each byte is the termination flag: `0` means another byte follows; `1` marks the final byte.
- Bits 0–6 (`0x7F`) of each byte carry a 7-bit payload digit `d`.
- Each continuation step adds `shift` (`2^7`, `2^14`, ...) to the accumulated value before reading the next byte. This eliminates overlong encodings: every `u64` value in `[0, MAX_VLV]` has a unique 1-to-10-byte wire representation.

#### Decoding a `vlv`

Start with `value = 0` and `shift = 1`. Repeat:

1. Read the next byte `x` (reject if no bytes remain in the allowed region).
2. Let `d = x & 0x7F`. Compute `d * shift` and add it to `value` using exact or checked arithmetic (reject if either step exceeds `MAX_VLV`).
3. If `(x & 0x80) != 0`, return `value`.
4. Multiply `shift` by `128` and add `shift` to `value` using exact or checked arithmetic (reject if either step exceeds `MAX_VLV`).

#### Encoding a `vlv`

Given `data` in `[0, MAX_VLV]`, repeat:

1. Let `d = data & 0x7F` and replace `data` with `data >> 7`.
2. If `data == 0`, emit `0x80 | d` and stop.
3. Otherwise emit `d`, replace `data` with `data - 1`, and continue.

### 2.4 XOR Record

Each record skips zero or more unchanged bytes, XORs a contiguous run of bytes, and terminates with a `0x00` byte that advances the cursor by 1 byte:

| Field | Size (bytes) | Constraints |
| --- | --- | --- |
| `skip` | 1–10 (`vlv`) | Number of unchanged bytes to skip before XORing. |
| `xor_bytes` | variable (`>= 0`) | Non-zero XOR difference bytes (`0x01` to `0xFF` inclusive). |
| `terminator` | 1 (`u8`) | MUST be `0x00`; terminates `xor_bytes` and advances the cursor by 1 byte. |

An empty `xor_bytes` sequence (`skip` followed immediately by `0x00`) is valid on decode and skips `skip + 1` unchanged bytes; patch creators SHOULD NOT emit empty XOR runs.

### 2.5 Footer

The final 12 bytes of every UPS file are three little-endian `u32` CRC-32/ISO-HDLC checksums:

| Field | Offset from End | Size (bytes) | Coverage |
| --- | --- | --- | --- |
| `source_crc32` | `-12` | 4 (`u32`) | Entire `source` ROM (`crc32(source)`). |
| `target_crc32` | `-8` | 4 (`u32`) | Entire `target` ROM (`crc32(target)`). |
| `patch_crc32` | `-4` | 4 (`u32`) | All preceding patch bytes `[0, len(patch) - 4)`, including `source_crc32` and `target_crc32`. |

---

## 3. Codec

### 3.1 Abstract Model and Well-Formedness

Abstractly, a decoded UPS patch consists of:

- `source_size`: `u64`
- `target_size`: `u64`
- `records`: finite ordered sequence of records `(skip, xor_bytes)` where `skip` is a `u64` and every byte `b` in `xor_bytes` satisfies `b != 0x00`
- `source_crc32`: `u32`
- `target_crc32`: `u32`

Let `max_size = max(source_size, target_size)`. Well-formedness validates that every record stays within `[0, max_size)` using exact integer cursor positions starting from `pos = 0`. For each record `(skip, xor_bytes)` in `records` in sequence order:

1. `pos < max_size` and `skip < max_size - pos` MUST hold; let `start = pos + skip`.
2. `len(xor_bytes) <= max_size - start` MUST hold (every XOR byte, and the single skipped byte of an empty run, lies in `[0, max_size)`).
3. Advance `pos = start + len(xor_bytes) + 1`.

Because a record modifying the final byte at index `max_size - 1` advances `pos` to `max_size + 1` via its terminating `0x00` byte, `pos` lies in `[0, max_size + 1]` and Condition 1 rejects any subsequent record once `pos >= max_size`. Note that when `max_size == MAX_VLV`, `pos` can reach `2^64` after the final record, so implementations MUST track `pos` using exact or checked arithmetic (such as `u128` or a saturated/end-reached flag) rather than wrapping `u64`. Because `pos` strictly increases past every written span, records in a well-formed UPS patch never overlap.

Well-formedness does not validate `source_crc32` or `target_crc32` (which depend on the ROM bytes and are checked during patch application in Section 4.1).

`patch_crc32` is not an independent abstract field; it is uniquely determined by the encoded bytes preceding it.

### 3.2 Decoding

A decoder parses an input byte sequence `raw` as follows. Whenever a step below decodes a `vlv`, it reads within `[pos_raw, body_end)` and MUST reject `raw` if the `vlv` is unterminated before `body_end` or overflows `u64`:

1. **Minimum length and header check**: Reject `raw` if `len(raw) < 18` (4-byte header, two `>= 1`-byte header varints, and 12-byte footer) or `raw[0..4]` is not `UPS1`.
2. **Patch checksum check**: Let `body_end = len(raw) - 12`. Read the trailing `u32` at `raw[len(raw) - 4 .. len(raw)]` as `patch_crc32`, and reject `raw` if `patch_crc32 != crc32(raw[0 .. len(raw) - 4])`.
3. **Header fields**: Starting at `pos_raw = 4`, decode `source_size` and `target_size` as `vlv`.
4. **Record loop**: Initialize the exact integer ROM cursor `pos = 0` (without wrapping `u64` at `max_size + 1`). While `pos_raw < body_end`:
   - Decode `skip` (`vlv`).
   - Read bytes from `raw[pos_raw..body_end]` until encountering `0x00`; reject `raw` if `body_end` is reached before `0x00` (unterminated XOR record).
   - Let `xor_bytes` be the non-zero bytes read before `0x00`, and advance `pos_raw` past the `0x00` terminator.
   - Validate `(skip, xor_bytes)` against `pos` and `max(source_size, target_size)` and update `pos` per Section 3.1 (rejecting `raw` on any bounds violation), then append `(skip, xor_bytes)`.
5. **Footer checksums**: At `pos_raw == body_end`, read `source_crc32` (`u32`) and `target_crc32` (`u32`) from `raw[body_end .. body_end + 8]`.

Every iteration of Step 4 consumes at least 2 bytes (at least 1 byte for `skip` plus the `0x00` terminator), so decoding always terminates in finite time. The rejection reasons in parentheses above are informative; implementations MAY choose their own error types, granularity, and check order (for instance, verifying `patch_crc32` before or after parsing the body) as long as every valid input is accepted and every invalid input is rejected.

### 3.3 Encoding

An encoder MUST reject any patch that violates Section 3.1. For a well-formed patch, encoding emits the following bytes in order:

1. The 4-byte `UPS1` header.
2. `source_size` and `target_size` as `vlv` (Section 2.3).
3. Each record `(skip, xor_bytes)` in `records` in sequence order: `skip` as `vlv`, followed by `xor_bytes`, followed by `0x00`.
4. `source_crc32` and `target_crc32` as little-endian `u32`.
5. `patch_crc32` as a little-endian `u32`, computed as `crc32` over all bytes emitted in Steps 1–4.

---

## 4. Operations

### 4.1 Applying a Patch

UPS patches are symmetric: applying a well-formed decoded patch `patch` to an input ROM `input` automatically selects either the forward (`source` to `target`) or reverse (`target` to `source`) direction:

1. **Direction and input validation**:
   - If `len(input) == patch.source_size` and `crc32(input) == patch.source_crc32`: set `output_size = patch.target_size` and `expected_crc32 = patch.target_crc32` (forward application).
   - Otherwise, if `len(input) == patch.target_size` and `crc32(input) == patch.target_crc32`: set `output_size = patch.source_size` and `expected_crc32 = patch.source_crc32` (reverse application).
   - Otherwise, reject the input.
2. **Output initialization**:
   - Construct `output` of length `output_size`, where for every index `i` in `[0, output_size)`, `output[i] = pad(input, i)` (copying `input` up to `min(len(input), output_size)` and zero-filling any remainder when growing).
3. **Sequential record application**:
   - Initialize the exact integer cursor `pos = 0`. For each record `(skip, xor_bytes)` in `patch.records` in file order:
     - Set `pos = pos + skip`.
     - For each byte `x` in `xor_bytes`:
       - If `pos < output_size`, replace `output[pos]` with `output[pos] ^ x`.
       - Increment `pos` by `1`.
     - Increment `pos` by `1` (for the terminating `0x00` byte; by Section 3.1, `pos` stays in `[0, max(source_size, target_size) + 1]` and no subsequent record can exist once `pos >= max(source_size, target_size)`).
4. **Output validation**:
   - Reject if `crc32(output) != expected_crc32`.
   - Return `output`.

If both forward and reverse conditions match in Step 1 (which occurs only when `source_size == target_size` and `source_crc32 == target_crc32`), both branches choose the exact same `output_size` and `expected_crc32`, so application is always deterministic.

Notice that in Step 3, when shrinking (`output_size < max(source_size, target_size)`), records may contain XOR bytes at indices `>= output_size` so that the patch can reconstruct the larger ROM when applied in reverse; those bytes are ignored in the shrinking direction because `pos >= output_size`.

### 4.2 Creating a Patch

#### Expressibility Condition

A pair `(source, target)` is expressible as a UPS patch if and only if `len(source) <= MAX_VLV` and `len(target) <= MAX_VLV`.

#### Patch Creator Contract

For any finite byte sequences `source` and `target`:

1. **Completeness**: Patch creation MUST succeed if and only if `(source, target)` satisfies the expressibility condition above.
2. **Validity**: Every created patch MUST be accepted by decoding (Section 3.2).
3. **Orientation**: Every created patch MUST set `source_size == len(source)`, `target_size == len(target)`, `source_crc32 == crc32(source)`, and `target_crc32 == crc32(target)` (preserving compatibility with forward-only appliers).
4. **Forward soundness**: Applying every created patch to `source` (Section 4.1) MUST succeed and produce `target`.
5. **Reversibility (reverse soundness)**: Applying every created patch to `target` (Section 4.1) MUST succeed and produce `source`.
6. **No empty XOR runs (SHOULD)**: Patch creation SHOULD NOT emit records with empty `xor_bytes`.

Forward soundness and reversibility together require comparing `pad(source, i)` against `pad(target, i)` across the entire interval `[0, max(len(source), len(target)))` and emitting XOR differences wherever `pad(source, i) != pad(target, i)`. Together with Orientation, emitting no empty XOR runs determines a unique minimal reversible patch for every `(source, target)`.

---

## 5. Verification Properties

### 5.1 Trusted Specification Core (TCB)

To keep formal verification auditable, a proof of compliance SHOULD formalize only four small definitions as its trusted specification core:

1. **CRC-32** (Section 1): the pure `CRC-32/ISO-HDLC` function mapping a byte sequence to a `u32`.
2. **Well-formedness** (Section 3.1): whether an abstract patch satisfies the non-zero XOR byte and cursor bounds rules.
3. **Encoding** (Section 3.3): the pure mapping from a well-formed abstract patch to wire bytes (including `encode_vlv` and `patch_crc32`).
4. **Patch application** (Section 4.1): the pure partial bidirectional mapping from `(input, patch)` to `output`.

Varint decoding, full patch decoding, executable encoding, executable application, and patch creation do not need to be trusted; they are verified directly against these four definitions.

### 5.2 Proof Obligations

A formally verified implementation claiming compliance with this specification MUST prove the following theorems against the trusted core. For invalid inputs, correctness requires only that the implementation rejects them (returns an error); specific error variants are outside the scope of formal verification.

All executable operations (`decode`, `encode`, `apply`, and `create`) MUST terminate without panic or arithmetic overflow on every finite input (including `pos = 2^64` in `decode` when `max_size == MAX_VLV`). For in-memory implementations whose byte buffers are bounded by a platform capacity (such as `isize::MAX` in Rust), obligations producing an output byte sequence (`encode`, `apply`, and `create`) MAY be conditioned on the required output fitting within that capacity (returning an explicit capacity error otherwise).

1. **Varint bijection**:
   - Decoding a `vlv` on `raw` succeeds with value `val` and unread suffix `rest` if and only if `0 <= val <= MAX_VLV` and `raw` is the concatenation of `encode_vlv(val)` followed by `rest`.
2. **Decoder soundness and completeness (bijection)**:
   - Executable decoding succeeds with `patch` on `raw` if and only if `patch` is well-formed and TCB `encode(patch) == raw`.
   - Corollary: decoding rejects every byte sequence with a corrupt `patch_crc32`, truncated or unterminated records, overflowing varints, or out-of-bounds record positions, and TCB encoding followed by decoding (and vice versa) is an exact round-trip.
3. **Encoder equivalence and rejection**:
   - Executable encoding succeeds with `raw` on `patch` if and only if `patch` is well-formed and `raw` equals TCB `encode(patch)` (within output capacity).
4. **Application equivalence**:
   - For any well-formed `patch` and input ROM `input`, executable patch application succeeds with `output` if and only if TCB `apply(input, patch)` succeeds with `output` (within output capacity), without arithmetic overflow or out-of-bounds indexing.
5. **Application bounds and length safety**:
   - For any well-formed `patch` and `input` matching either `(patch.source_size, patch.source_crc32)` or `(patch.target_size, patch.target_crc32)`, record execution (Steps 2–3) never overflows arithmetic or indexes out of bounds of `input` or `output`, and constructs an `output` of the selected `output_size` prior to Step 4's `expected_crc32` check.
6. **Creation soundness, orientation, and reversibility**:
   - Whenever creation succeeds with wire bytes `raw` on `(source, target)`, there exists a well-formed `patch` such that TCB `encode(patch) == raw`, `patch.source_size == len(source)`, `patch.target_size == len(target)`, `patch.source_crc32 == crc32(source)`, `patch.target_crc32 == crc32(target)`, TCB `apply(source, patch)` succeeds with `target`, and TCB `apply(target, patch)` succeeds with `source`.
7. **Creation completeness**:
   - If `(source, target)` violates the expressibility condition of Section 4.2, creation MUST reject it.
   - If `(source, target)` satisfies the expressibility condition of Section 4.2, creation MUST succeed (or, for bounded-memory implementations, return an explicit capacity error only when the creator's output cannot fit within platform capacity; implementations SHOULD prove a concrete sufficient bound, such as worst-case minimal-patch output fitting within capacity, under which success is guaranteed).

---

## 6. Ambiguities and Tool Divergences

UPS was created by Near (byuu) in 2008 as a symmetric, checksummed successor to IPS (later succeeded by BPS). Existing implementations differ significantly on reverse application, record bounds, and shrinking patches.

### 6.1 Reference Comparison Matrix

| Edge Case | [RetroArch (`task_patch.c`, bSNES port)][retroarch-ups] | [mGBA (`patch-ups.c`)][mgba-ups] | [RomPatcher.js (`RomPatcher.format.ups.js`)][rompatcher-js-ups] | This Specification |
| --- | --- | --- | --- | --- |
| **Varint integer width and overflow** | Checked `u64` decode, then capped to `u32` (`UINT_MAX`) | `size_t` without overflow check; returns `0` on EOF | JS `Number`; bug: `shift << 7` wraps on 6-byte varints (`>= 0x8_1020_4080`, ~32.25 GiB) and `data >> 7` wraps at `>= 2^31` (2 GiB) | Checked `u64` (`1`–`10` bytes); reject overflow |
| **Bidirectional (reverse) application** | Supported (matches either source or target size + CRC-32) | Forward-only (`inSize == source_size`) | Forward-only | Supported (automatic forward or reverse selection) |
| **Empty XOR run (`skip` + `0x00`)** | Accepted; skips `skip + 1` unchanged bytes | Accepted; skips `skip + 1` unchanged bytes | Accepted; skips `skip + 1` unchanged bytes | Accepted when `pos + skip < max_size`; creators SHOULD NOT emit |
| **Records extending past `max(source_size, target_size)`** | Allowed (reads `0`, drops writes past `target_size`; noted as DoS risk in [`patch_stream.c`][retroarch-ups-stream]) | Rejects XOR writes at `offset >= outSize` (breaks reversible shrinking patches) | Silently ignores writes past `target_size`; no bounds check | Enforced in decode: every XOR byte and empty skip MUST lie in `[0, max(source_size, target_size))` |
| **Checksum enforcement** | All three CRC-32 checks are hard errors | Checks `patch_crc32` and `target_crc32`; skips `source_crc32` | `patch_crc32` always hard error; source/target optional via `validate` | All three CRC-32 checks are hard errors (`patch_crc32` in decode; input/output in apply) |
| **Shrinking ROMs in patch creation** | Applier only | Applier only | Stops diffing at `len(target)`, producing non-reversible patches | Diffs across `[0, max(len(source), len(target)))` for full reversibility |

### 6.2 Rationale for Design Choices

1. **Bidirectional application and reversible creation (follows [RetroArch / bSNES][retroarch-ups] over [mGBA][mgba-ups] and [RomPatcher.js][rompatcher-js-ups])**:
   XOR symmetry is the defining design feature of UPS. Supporting reverse application in `apply` and requiring diffing across `max(len(source), len(target))` in `create` honors that design and allows every created patch to undo itself without storing a second patch.
2. **Enforce record bounds within `max(source_size, target_size)` during decoding**:
   Allowing unbounded `skip` values enables tiny patches to trigger multi-gigabyte skip loops (as documented in [RetroArch's streaming applier][retroarch-ups-stream]), while capping writes at `output_size` (as in [mGBA][mgba-ups]) breaks reversible shrinking patches. Bounding every record to `[0, max(source_size, target_size))` during decoding blocks both bugs while preserving codec bijection.
3. **Accept empty XOR runs on decode, avoid on create**:
   All three reference implementations accept empty XOR runs as skipping `skip + 1` unchanged bytes. Allowing them within `[0, max_size)` maintains compatibility with hand-crafted patches while guiding patch creators toward the unique minimal reversible encoding.
4. **Hard enforcement of all sizes and all three CRC-32 checksums (follows [RetroArch][retroarch-ups])**:
   Requiring exact input size and matching CRC-32 for the patch, input ROM, and output ROM detects wrong ROMs and corrupt patches up to CRC-32 collision resistance.

---

## 7. References

- [RetroArch UPS patcher (`tasks/task_patch.c`)][retroarch-ups]
- [RetroArch streaming UPS patcher (`tasks/patch_stream.c`)][retroarch-ups-stream]
- [mGBA UPS patcher (`src/util/patch-ups.c`)][mgba-ups]
- [RomPatcher.js (`RomPatcher.format.ups.js`)][rompatcher-js-ups]

[retroarch-ups]: https://github.com/libretro/RetroArch/blob/master/tasks/task_patch.c
[retroarch-ups-stream]: https://github.com/libretro/RetroArch/blob/master/tasks/patch_stream.c
[mgba-ups]: https://github.com/mgba-emu/mgba/blob/master/src/util/patch-ups.c
[rompatcher-js-ups]: https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.ups.js
