# BPS Patch Format Specification

- **Format**: Beat Patching System (BPS), version 1
- **File extension**: `.bps`
- **Magic header**: `BPS1` (`42 50 53 31`)

## 1. Scope and Conventions

This document specifies the BPS version 1 binary patch format: its wire syntax, variable-length integer encoding, CRC-32 integrity checks, codec rules, patch application and creation semantics, and verification properties.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, and MAY are used in their standard RFC 2119 normative sense.

Because existing BPS implementations disagree on several edge cases (such as integer widths, checksum enforcement, and out-of-bounds copies), this document defines one canonical behavior and records tool divergences and rationale in [Section 6](#6-ambiguities-and-tool-divergences).

### Primitives and Notation

- **`u32`**: 4-byte unsigned integer stored in little-endian (least-significant byte first) order: bytes `[b0, b1, b2, b3]` have value `b0 + b1 * 2^8 + b2 * 2^16 + b3 * 2^24` (`0` to `4,294,967,295`).
- **`u64`**: Unsigned integer in `[0, 2^64 - 1]` (`0` to `18,446,744,073,709,551,615`).
- **`vlv`**: Variable-length unsigned integer encoding a `u64` in 1 to 10 bytes (Section 2.3).
- **`crc32(bytes)`**: Standard CRC-32/ISO-HDLC (IEEE 802.3 / PKZIP) checksum of a byte sequence: 32-bit width, polynomial `0x04C11DB7` (reflected `0xEDB88320`), initial value `0xFFFFFFFF`, reflected input and output, final XOR `0xFFFFFFFF` (check value `0xCBF43926` for ASCII `"123456789"`).

A ROM, metadata payload, or patch is a finite, zero-indexed sequence of 8-bit bytes. Half-open intervals `[a, b)` contain all indices `i` with `a <= i < b`, and `s[a..b]` denotes the contiguous subsequence of `s` at indices `[a, b)`.

---

## 2. Wire Format

### 2.1 Constants

| Constant | Hex | Decimal | Description |
| --- | --- | --- | --- |
| `MAX_VLV` | `0xFFFF_FFFF_FFFF_FFFF` | 18,446,744,073,709,551,615 | Largest representable `vlv` value (`2^64 - 1`) |
| `MAX_ACTION_LEN` | `0x4000_0000_0000_0000` | 4,611,686,018,427,387,904 | Largest action byte count (`2^62`) |
| `MAX_OFFSET_MAG` | `0x7FFF_FFFF_FFFF_FFFF` | 9,223,372,036,854,775,807 | Largest relative offset magnitude (`2^63 - 1`) |

### 2.2 File Structure

A BPS file consists of seven contiguous sections in order:

| Section | Size (bytes) | Description |
| --- | --- | --- |
| Header | 4 | MUST be `42 50 53 31` (`"BPS1"`). |
| `source_size` | 1–10 (`vlv`) | Expected byte length of the source ROM. |
| `target_size` | 1–10 (`vlv`) | Expected byte length of the target ROM. |
| `metadata_size` | 1–10 (`vlv`) | Byte length of the metadata section (`0` if absent). |
| `metadata` | `metadata_size` | Optional opaque metadata bytes; creators SHOULD emit valid UTF-8. |
| Actions | variable | Zero or more delta actions ending at byte index `len(patch) - 12`. |
| Footer | 12 | Three little-endian `u32` checksums: `source_crc32`, `target_crc32`, `patch_crc32`. |

### 2.3 Variable-Length Integer (`vlv`)

BPS uses a bijective base-128 variable-length encoding for unsigned integers, ordered from least-significant 7-bit digit to most-significant:

- Bit 7 (`0x80`) of each byte is the termination flag: `0` means another byte follows; `1` marks the final byte.
- Bits 0–6 (`0x7F`) of each byte carry a 7-bit payload digit `d`.
- Unlike LEB128, each continuation step adds `shift` (`2^7`, `2^14`, ...) to the accumulated value before reading the next byte. This eliminates overlong encodings: every `u64` value in `[0, MAX_VLV]` has a unique 1-to-10-byte wire representation.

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

### 2.4 Signed Relative Offset

`SourceCopy` and `TargetCopy` actions encode a signed relative seek as a single `vlv` in sign-magnitude form:

- `negative = (raw & 1) == 1` (bit 0 is `1` for negative, `0` for non-negative).
- `magnitude = raw >> 1` (bits 1–63 carry the unsigned distance in `[0, 2^63 - 1]`).
- Conversely, `(negative, magnitude)` encodes as `(magnitude << 1) | (1 if negative else 0)`.

Both `(false, 0)` (`raw == 0`, byte `0x80`) and `(true, 0)` (`raw == 1`, byte `0x81`, negative zero) represent a zero displacement during application. Decoders MUST accept `raw == 1` as a zero displacement; patch creators SHOULD emit `raw == 0`.

### 2.5 Action Encoding

Each action begins with a `command` (`vlv`) packing a 2-bit action type and a byte count:

- `action_type = command & 3`
- `length = (command >> 2) + 1` (always in `[1, 2^62]`)
- Conversely, `(action_type, length)` encodes as `((length - 1) << 2) | action_type`.

| `action_type` | Name | Following Fields | Description |
| --- | --- | --- | --- |
| `0` | `SourceRead` | none | Copy `length` bytes from `source` at the current output position. |
| `1` | `TargetRead` | `payload` (`length` literal bytes) | Emit `length` literal bytes directly from the patch. |
| `2` | `SourceCopy` | `offset` (`vlv`, sign-magnitude) | Seek `source_offset` by `offset`, then copy `length` bytes from `source`. |
| `3` | `TargetCopy` | `offset` (`vlv`, sign-magnitude) | Seek `target_offset` by `offset`, then copy `length` bytes sequentially from `target`. |

### 2.6 Footer

The final 12 bytes of every BPS file are three little-endian `u32` CRC-32/ISO-HDLC checksums:

| Field | Offset from End | Size (bytes) | Coverage |
| --- | --- | --- | --- |
| `source_crc32` | `-12` | 4 (`u32`) | Entire `source` ROM (`crc32(source)`). |
| `target_crc32` | `-8` | 4 (`u32`) | Entire `target` ROM (`crc32(target)`). |
| `patch_crc32` | `-4` | 4 (`u32`) | All preceding patch bytes `[0, len(patch) - 4)`, including `source_crc32` and `target_crc32`. |

---

## 3. Codec

### 3.1 Abstract Model and Well-Formedness

Abstractly, a decoded BPS patch consists of:

- `source_size`: `u64`
- `target_size`: `u64`
- `metadata`: finite byte sequence with `len(metadata) <= MAX_VLV`
- `actions`: finite ordered sequence of actions, each one of:
  - **SourceRead**: `length` with `1 <= length <= MAX_ACTION_LEN`
  - **TargetRead**: `payload` with `1 <= len(payload) <= MAX_ACTION_LEN`
  - **SourceCopy**: `(length, negative, magnitude)` with `1 <= length <= MAX_ACTION_LEN` and `0 <= magnitude <= MAX_OFFSET_MAG`
  - **TargetCopy**: `(length, negative, magnitude)` with `1 <= length <= MAX_ACTION_LEN` and `0 <= magnitude <= MAX_OFFSET_MAG`
- `source_crc32`: `u32`
- `target_crc32`: `u32`

Because `source_size` and `target_size` are declared in the patch header, well-formedness also validates that all action offsets and lengths stay within bounds and produce exactly `target_size` bytes. Starting from `output_offset = 0`, `source_offset = 0`, and `target_offset = 0`, every action in `actions` (with byte count `length`, where `length = len(payload)` for `TargetRead`) MUST satisfy:

- **Output capacity**: `length <= target_size - output_offset`.
- **`SourceRead(length)`**: `output_offset <= source_size` and `length <= source_size - output_offset`.
- **`TargetRead(payload)`**: no additional cursor constraint.
- **`SourceCopy(length, negative, magnitude)`**:
  - If `negative`: `magnitude <= source_offset`; set `source_offset = source_offset - magnitude`.
  - If not `negative`: `magnitude <= source_size - source_offset`; set `source_offset = source_offset + magnitude`.
  - `length <= source_size - source_offset`; set `source_offset = source_offset + length`.
- **`TargetCopy(length, negative, magnitude)`**:
  - If `negative`: `magnitude <= target_offset`; set `target_offset = target_offset - magnitude`.
  - If not `negative`: `magnitude <= output_offset - target_offset`; set `target_offset = target_offset + magnitude`.
  - `target_offset < output_offset` (every byte read MUST already have been written); set `target_offset = target_offset + length`.
- After each action, advance `output_offset = output_offset + length`.
- **Exact output length**: After all actions have been processed, `output_offset == target_size`.

By induction, these rules maintain `output_offset <= target_size`, `source_offset <= source_size`, and `target_offset <= output_offset` before every action, so none of the subtractions above underflow.

Well-formedness does not require `metadata` to be valid UTF-8, and does not validate `source_crc32` or `target_crc32` (which depend on the ROM bytes and are checked during patch application in Section 4.1).

`patch_crc32` is not an independent abstract field; it is uniquely determined by the encoded bytes preceding it.

### 3.2 Decoding

A decoder parses an input byte sequence `raw` as follows. Whenever a step below decodes a `vlv`, it reads within `[pos, body_end)` and MUST reject `raw` if the `vlv` is unterminated before `body_end` or overflows `u64`:

1. **Minimum length and header check**: Reject `raw` if `len(raw) < 19` (4-byte header, three `>= 1`-byte header varints, and 12-byte footer) or `raw[0..4]` is not `BPS1`.
2. **Patch checksum check**: Let `body_end = len(raw) - 12`. Read the trailing `u32` at `raw[len(raw) - 4 .. len(raw)]` as `patch_crc32`, and reject `raw` if `patch_crc32 != crc32(raw[0 .. len(raw) - 4])`.
3. **Header fields**: Starting at `pos = 4`:
   - Decode `source_size`, `target_size`, and `metadata_size` as `vlv`.
   - If `metadata_size > body_end - pos`, reject `raw` (truncated metadata).
   - Read `metadata_size` bytes as `metadata` and advance `pos` by `metadata_size`.
4. **Action loop**: Initialize `output_offset = 0`, `source_offset = 0`, and `target_offset = 0`. While `pos < body_end`:
   - Decode `command` (`vlv`) and compute `action_type = command & 3` and `length = (command >> 2) + 1`.
   - If `action_type == 0` (`SourceRead`): construct `SourceRead(length)`.
   - If `action_type == 1` (`TargetRead`):
     - If `length > body_end - pos`, reject `raw` (truncated literal payload).
     - Read `length` bytes as `payload`, advance `pos` by `length`, and construct `TargetRead(payload)`.
   - If `action_type == 2` (`SourceCopy`) or `action_type == 3` (`TargetCopy`):
     - Decode `raw_offset` (`vlv`), compute `negative = (raw_offset & 1) == 1` and `magnitude = raw_offset >> 1`, and construct `SourceCopy(length, negative, magnitude)` or `TargetCopy(length, negative, magnitude)`.
   - Validate and update `output_offset`, `source_offset`, and `target_offset` per Section 3.1 (rejecting `raw` on any bounds violation), then append the action.
5. **Final length and footer checksums**: At `pos == body_end`:
   - Reject `raw` if `output_offset != target_size`.
   - Read `source_crc32` (`u32`) and `target_crc32` (`u32`) from `raw[body_end .. body_end + 8]`.

Every iteration of Step 4 consumes at least 1 byte (the `command` varint), so decoding always terminates in finite time. The rejection reasons in parentheses above are informative; implementations MAY choose their own error types, granularity, and check order (for instance, verifying `patch_crc32` before or after parsing the body) as long as every valid input is accepted and every invalid input is rejected.

### 3.3 Encoding

An encoder MUST reject any patch that violates Section 3.1. For a well-formed patch, encoding emits the following bytes in order:

1. The 4-byte `BPS1` header.
2. `source_size`, `target_size`, and `len(metadata)` as `vlv` (Section 2.3), followed by `metadata`.
3. Each action in `actions` in sequence order, encoded per Sections 2.3–2.5.
4. `source_crc32` and `target_crc32` as little-endian `u32`.
5. `patch_crc32` as a little-endian `u32`, computed as `crc32` over all bytes emitted in Steps 1–4.

---

## 4. Operations

### 4.1 Applying a Patch

Applying a well-formed decoded patch `patch` to a source ROM `source` is a partial operation that either returns a target ROM `target` or fails:

1. **Source validation**:
   - Reject if `len(source) != patch.source_size`.
   - Reject if `crc32(source) != patch.source_crc32`.
2. **State initialization**:
   - Let `target` be an empty byte sequence (the current output position is `output_offset = len(target)`).
   - Let `source_offset = 0` and `target_offset = 0`.
3. **Sequential action execution**: For each action in `patch.actions` in file order, let `output_offset = len(target)`:
   - **`SourceRead(length)`**:
     - Append `source[output_offset .. output_offset + length]` to `target`.
     - `source_offset` and `target_offset` are unchanged.
   - **`TargetRead(payload)`**:
     - Append `payload` to `target`.
     - `source_offset` and `target_offset` are unchanged.
   - **`SourceCopy(length, negative, magnitude)`**:
     - Update `source_offset` by `-magnitude` if `negative`, or `+magnitude` otherwise.
     - Append `source[source_offset .. source_offset + length]` to `target` and set `source_offset = source_offset + length`.
     - `target_offset` is unchanged.
   - **`TargetCopy(length, negative, magnitude)`**:
     - Update `target_offset` by `-magnitude` if `negative`, or `+magnitude` otherwise.
     - Repeat `length` times: read `b = target[target_offset]`, append `b` to `target`, and increment `target_offset` by `1`.
     - `source_offset` is unchanged.
4. **Target validation**:
   - Reject if `crc32(target) != patch.target_crc32`.
   - Return `target`.

Because `patch` is well-formed (Section 3.1) and `len(source) == patch.source_size`, every seek and byte read in Step 3 is guaranteed to stay within bounds without arithmetic overflow, and `len(target) == patch.target_size` holds automatically upon completing Step 3.

Because `TargetCopy` reads and appends one byte at a time, overlapping copies where `target_offset + length > output_offset` repeat the pattern `target[target_offset .. output_offset]` (for example, `target_offset == output_offset - 1` repeats a single byte `length` times as run-length encoding). Because `target_offset < output_offset` before the loop, `target_offset + k < output_offset + k == len(target)` holds at every step `0 <= k < length`, so every read accesses an already-written byte.

### 4.2 Creating a Patch

The wire bytes produced when creating a BPS patch from a source ROM `source`, a target ROM `target`, and optional `metadata` are not uniquely determined by the format: patch creators are free to choose linear scanning, hash chains, suffix arrays, match thresholds, or `TargetCopy` self-overlap strategies.

#### Expressibility Condition

A tuple `(source, target, metadata)` is expressible as a BPS patch if and only if `len(source)`, `len(target)`, and `len(metadata)` each lie in `[0, MAX_VLV]` (for example, by emitting zero actions when `len(target) == 0`, or chunking `target` into `TargetRead` actions of length at most `MAX_ACTION_LEN`).

#### Patch Creator Contract

For any finite byte sequences `source`, `target`, and `metadata`:

1. **Completeness**: Patch creation MUST succeed if and only if `(source, target, metadata)` satisfies the expressibility condition above.
2. **Validity**: Every created patch MUST be accepted by decoding (Section 3.2), and the decoded patch MUST preserve `metadata` verbatim.
3. **Soundness**: Applying every created patch to `source` (Section 4.1) MUST succeed and produce `target`.
4. **Canonical zero offset (SHOULD)**: Patch creation SHOULD emit `(false, 0)` (`0x80`), never negative zero `(true, 0)` (`0x81`), for zero relative offsets.

---

## 5. Verification Properties

### 5.1 Trusted Specification Core (TCB)

To keep formal verification auditable, a proof of compliance SHOULD formalize only four small definitions as its trusted specification core:

1. **CRC-32** (Section 1): the pure `CRC-32/ISO-HDLC` function mapping a byte sequence to a `u32`.
2. **Well-formedness** (Section 3.1): whether an abstract patch satisfies the field and action bounds.
3. **Encoding** (Section 3.3): the pure mapping from a well-formed abstract patch to wire bytes (including `encode_vlv` and `patch_crc32`).
4. **Patch application** (Section 4.1): the pure partial mapping from `(source, patch)` to `target`.

Varint decoding, full patch decoding, executable encoding, executable application, and patch creation do not need to be trusted; they are verified directly against these four definitions.

### 5.2 Proof Obligations

A formally verified implementation claiming compliance with this specification MUST prove the following theorems against the trusted core. For invalid inputs, correctness requires only that the implementation rejects them (returns an error); specific error variants are outside the scope of formal verification.

All executable operations (`decode`, `encode`, `apply`, and `create`) MUST terminate without panic or arithmetic overflow on every finite input. For in-memory implementations whose byte buffers are bounded by a platform capacity (such as `isize::MAX` in Rust), obligations producing an output byte sequence (`encode`, `apply`, and `create`) MAY be conditioned on the required output fitting within that capacity (returning an explicit capacity error otherwise).

1. **Varint bijection**:
   - Decoding a `vlv` on `raw` succeeds with value `val` and unread suffix `rest` if and only if `0 <= val <= MAX_VLV` and `raw` is the concatenation of `encode_vlv(val)` followed by `rest`.
2. **Decoder soundness and completeness (bijection)**:
   - Executable decoding succeeds with `patch` on `raw` if and only if `patch` is well-formed and TCB `encode(patch) == raw`.
   - Corollary: decoding rejects every byte sequence with a corrupt `patch_crc32`, truncated fields, overflowing varints, out-of-bounds action seeks/reads, or mismatched total output length, and TCB encoding followed by decoding (and vice versa) is an exact round-trip.
3. **Encoder equivalence and rejection**:
   - Executable encoding succeeds with `raw` on `patch` if and only if `patch` is well-formed and `raw` equals TCB `encode(patch)` (within output capacity).
4. **Application equivalence**:
   - For any well-formed `patch` and source ROM `source`, executable patch application succeeds with `target` if and only if TCB `apply(source, patch)` succeeds with `target` (within output capacity), without arithmetic overflow or out-of-bounds indexing.
5. **Application bounds and length safety**:
   - For any well-formed `patch` and `source` with `len(source) == patch.source_size`, action execution (Steps 2–3) never overflows arithmetic or indexes out of bounds of `source` or `target`, and constructs a `target` of length `patch.target_size` prior to Step 4's `target_crc32` check.
6. **Creation soundness**:
   - Whenever creation succeeds with wire bytes `raw` on `(source, target, metadata)`, there exists a well-formed `patch` such that TCB `encode(patch) == raw`, `patch.metadata == metadata`, and TCB `apply(source, patch)` succeeds with `target`.
7. **Creation completeness**:
   - If `(source, target, metadata)` violates the expressibility condition of Section 4.2, creation MUST reject it.
   - If `(source, target, metadata)` satisfies the expressibility condition of Section 4.2, creation MUST succeed (or, for bounded-memory implementations, return an explicit capacity error only when the creator's output cannot fit within platform capacity; implementations SHOULD prove a concrete sufficient bound, such as worst-case `TargetRead`-only output fitting within capacity, under which success is guaranteed).

---

## 6. Ambiguities and Tool Divergences

BPS was created by Near (byuu) as part of the Beat patcher. While the core wire format is well-specified, widely deployed implementations diverge on bounds checking, integer widths, and checksum enforcement.

### 6.1 Reference Comparison Matrix

| Edge Case | [ares (`nall/beat/single`)][ares-bps-apply] | [RetroArch (`task_patch.c`)][retroarch-bps] | [RomPatcher.js (`RomPatcher.format.bps.js`)][rompatcher-js-bps] | This Specification |
| --- | --- | --- | --- | --- |
| **Varint integer width and overflow** | Decodes `u64` without overflow check; truncates sizes/lengths/offsets to `u32`/`s32` | Checked `u64` with explicit overflow rejection | JS `Number`; bug: `shift <<= 7` wraps on 6-byte varints (`>= 0x8_1020_4080`, ~32.25 GiB) and `data >>= 7` wraps at `>= 2^31` (2 GiB) | Checked `u64` (`1`–`10` bytes); reject overflow |
| **Signed relative offset width** | Casts to `s32` (caps seeks at 2 GiB) | Unsigned `u64` magnitude + sign bit (no 32-bit cap) | JS `Number` via `Math.floor(v / 2)` | Unsigned `u64` magnitude (`< 2^63`) + sign bit |
| **Negative zero offset (`raw == 1`)** | Accepted as `0` | Accepted as `0` | Accepted as `0` | Accepted as `0` (preserved in abstract model); creators SHOULD emit `0` |
| **Metadata encoding** | Raw bytes appended to string; no bounds check against footer | Skips `metadata_size` bytes; checks against remaining length | Stops at NUL byte and reads Latin-1 via `BinFile.readString` | Opaque bytes bounded before footer; creators SHOULD emit UTF-8 |
| **Source size check** | Exact equality (`source_size == len(source)`) | Allows `len(source) >= source_size` | Not checked (only CRC-32 if `validate` is set) | Exact equality (`len(source) == source_size`) |
| **Checksum enforcement** | Non-fatal warnings (still returns `target`) | All three CRC-32 checks are hard errors | `patch_crc32` always hard error; source/target optional via `validate` | All three CRC-32 checks are hard errors (`patch_crc32` in decode; source/target in apply) |
| **Action output length vs `target_size`** | `len(target) != target_size` is a warning; no per-action cap | Rejects overshoot; does not reject undershoot (`target_crc32` hashed over `output_offset`) | Pre-allocated zeroed buffer; no explicit underflow/overflow check | Enforced in decode: reject overshoot per action and reject `output_offset != target_size` |
| **`TargetCopy` reading unwritten output (`target_offset >= output_offset`)** | Out-of-bounds read on `std::vector` (undefined behavior) | Checks against `target_size` instead of `output_offset` (reads uninitialized memory / wraps subtraction) | Reads `0x00` from pre-zeroed `Uint8Array` | Enforced in decode: reject whenever `target_offset >= output_offset` |

### 6.2 Rationale for Design Choices

1. **Checked `u64` varints and sign-magnitude offsets (follows [RetroArch][retroarch-bps] over [ares][ares-bps-apply] and [RomPatcher.js][rompatcher-js-bps])**:
   Truncating offsets to `s32` (as in `ares`) fails on disc images above 2 GiB, and JS 32-bit bitwise shifts (as in `RomPatcher.js`) break encoding at 2 GiB and decoding on 6-byte varints. Bounding varints to checked `u64` and storing relative offsets as `(negative, magnitude)` avoids signed-shift pitfalls, supports arbitrarily large images, and makes the codec an exact bijection including `-0`.
2. **Accept negative zero on decode, avoid on create (matches all three references)**:
   All three reference decoders accept `raw == 1` as zero displacement. Preserving `(negative, magnitude)` in the abstract model retains compatibility with any patch containing `-0` without sacrificing codec bijection.
3. **Opaque metadata bytes with UTF-8 recommendation**:
   Treating metadata as opaque bytes prevents decoders from rejecting patches with unusual metadata encodings while encouraging UTF-8 for interoperability and avoiding RomPatcher.js's NUL-truncation/Latin-1 bug.
4. **Hard enforcement of all sizes and all three CRC-32 checksums (follows [RetroArch][retroarch-bps] over [ares][ares-bps-apply])**:
   Integrity verification is the primary advantage of BPS over IPS. Requiring exact `source_size`, exact `target_size`, and all three CRC-32 matches detects wrong ROMs, truncated action sequences, and corrupt patches up to CRC-32 collision resistance.
5. **Strict `target_offset < output_offset` on `TargetCopy`**:
   `TargetCopy` copies from previously emitted target bytes; reading at or past `output_offset` has no well-defined byte value and causes undefined behavior or uninitialized reads in C/C++ implementations. Enforcing `target_offset < output_offset` makes application completely deterministic and memory-safe while permitting all valid overlapping RLE/LZ self-copies.

---

## 7. References

- [ares BPS patch applier (`nall/nall/beat/single/apply.hpp`)][ares-bps-apply]
- [ares BPS patch creator (`nall/nall/beat/single/create.hpp`)][ares-bps-create]
- [ares CRC-32 implementation (`nall/nall/hash/crc32.hpp`)][ares-crc32]
- [RetroArch BPS patcher (`tasks/task_patch.c`)][retroarch-bps]
- [RomPatcher.js (`RomPatcher.format.bps.js`)][rompatcher-js-bps]

[ares-bps-apply]: https://github.com/ares-emulator/ares/blob/master/nall/nall/beat/single/apply.hpp
[ares-bps-create]: https://github.com/ares-emulator/ares/blob/master/nall/nall/beat/single/create.hpp
[ares-crc32]: https://github.com/ares-emulator/ares/blob/master/nall/nall/hash/crc32.hpp
[retroarch-bps]: https://github.com/libretro/RetroArch/blob/master/tasks/task_patch.c
[rompatcher-js-bps]: https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.bps.js
