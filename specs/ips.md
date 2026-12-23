# IPS Patch Format Specification

- **Format**: International Patching System (IPS)
- **File extension**: `.ips`
- **Magic header**: `PATCH` (`50 41 54 43 48`)

## 1. Scope and Conventions

This document specifies the IPS binary patch format: its wire syntax, codec rules, patch application and creation semantics, and verification properties.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, and MAY are used in their standard RFC 2119 normative sense.

Because IPS has no single authoritative standard and existing tools disagree on edge cases, this document defines one canonical behavior and records tool divergences and rationale in [Section 6](#6-ambiguities-and-tool-divergences).

### Primitives and Notation

All multi-byte integer fields in IPS are unsigned and stored in big-endian (most-significant byte first) order:

- **`u16`**: 2 bytes `[b0, b1]` with value `b0 * 256 + b1` (`0` to `65,535`).
- **`u24`**: 3 bytes `[b0, b1, b2]` with value `b0 * 65536 + b1 * 256 + b2` (`0` to `16,777,215`).

A ROM or patch is a finite, zero-indexed sequence of 8-bit bytes. Half-open intervals `[a, b)` contain all indices `i` with `a <= i < b`.

---

## 2. Wire Format

### 2.1 Constants

| Constant | Hex | Decimal | Description |
| --- | --- | --- | --- |
| `EOF_OFFSET` | `0x454F46` | 4,542,278 | Numeric value of `"EOF"`; end marker when 0 or 3 bytes remain |
| `MAX_OFFSET` | `0xFF_FFFF` | 16,777,215 | Largest 24-bit record offset or truncation length (2^24 - 1) |
| `MAX_RECORD_LEN` | `0xFFFF` | 65,535 | Largest 16-bit record or RLE length (2^16 - 1) |
| `MAX_END` | `0x100_FFFE` | 16,842,750 | Largest exclusive write end (`MAX_OFFSET + MAX_RECORD_LEN`) |

### 2.2 File Structure

An IPS file consists of four contiguous sections in order:

| Section | Size (bytes) | Description |
| --- | --- | --- |
| Header | 5 | MUST be `50 41 54 43 48` (`"PATCH"`). |
| Records | variable | Zero or more regular or RLE records in application order. |
| End marker | 3 | MUST be `45 4F 46` (`"EOF"`). |
| Truncation trailer | 0 or 3 | Optional `u24` output length ceiling (SNESTool / Lunar IPS extension). |

### 2.3 Regular Record

A regular record writes a literal sequence of bytes starting at a ROM offset.

| Field | Size (bytes) | Constraints |
| --- | --- | --- |
| `offset` | 3 (`u24`) | `0` to `0xFF_FFFF` inclusive. Patch creators MUST avoid `0x454F46` (Section 4.2). |
| `size` | 2 (`u16`) | MUST be between `1` and `65,535` inclusive. |
| `payload` | `size` | Literal bytes to write to `[offset, offset + size)`. |

### 2.4 Run-Length Encoded (RLE) Record

When a record's 2-byte `size` field is `0x0000`, the record is run-length encoded and repeats a single byte value.

| Field | Size (bytes) | Constraints |
| --- | --- | --- |
| `offset` | 3 (`u24`) | `0` to `0xFF_FFFF` inclusive. Patch creators MUST avoid `0x454F46` (Section 4.2). |
| `size` | 2 (`u16`) | MUST be `0x0000` (identifies an RLE record). |
| `rle_size` | 2 (`u16`) | MUST be between `1` and `65,535` inclusive; `0` MUST be rejected. |
| `value` | 1 (`u8`) | Byte value to write `rle_size` times to `[offset, offset + rle_size)`. |

---

## 3. Codec

### 3.1 Abstract Model and Well-Formedness

Abstractly, a decoded IPS patch consists of:

- An ordered sequence of records, each either:
  - **Regular**: `(offset, payload)` where `0 <= offset <= 0xFF_FFFF` and `payload` is a sequence of `u8` bytes with `1 <= len(payload) <= 65,535`; or
  - **RLE**: `(offset, rle_size, value)` where `0 <= offset <= 0xFF_FFFF`, `1 <= rle_size <= 65,535`, and `value` is a `u8`.
- An optional truncation ceiling `truncate` with `0 <= truncate <= 0xFF_FFFF`.

For every well-formed record, its byte count `len` lies in `[1, 65,535]` and its exclusive end `end = offset + len` lies in `[1, MAX_END]` (`0x100_FFFE`).

Well-formedness places no ordering or non-overlap constraint on records, and does not forbid records whose `end` exceeds `truncate`.

### 3.2 Decoding

A decoder parses an input byte sequence as follows:

1. **Header check**: Reject the input if it has fewer than 5 bytes or does not begin with `PATCH`.
2. **Record loop**: Starting at byte position 5, repeat until the end marker is consumed:
   - If fewer than 3 bytes remain, reject the input (missing `EOF` marker or truncated record offset).
   - Read the 3-byte big-endian `offset`, advance the cursor by 3 bytes, and let `remaining` be the number of unread bytes after `offset`.
   - **End-marker check (MUST precede reading `size`)**: If `offset == 0x454F46` and `remaining` is `0` or `3`:
     - If `remaining == 0`, decoding succeeds with no truncation trailer.
     - If `remaining == 3`, decoding succeeds with `truncate` set to those 3 bytes as a big-endian `u24`.
   - Otherwise (including when `offset == 0x454F46` with `remaining` not in `{0, 3}`), parse a record at `offset`:
     - If fewer than 2 unread bytes remain, reject the input (truncated record size).
     - Read the 2-byte big-endian `size` and advance the cursor by 2 bytes.
     - If `size == 0` (RLE record):
       - If fewer than 3 unread bytes remain, reject the input (truncated RLE record).
       - Read `rle_size` (2 bytes) and `value` (1 byte), and advance the cursor by 3 bytes. If `rle_size == 0`, reject the input (zero-length RLE).
       - Append the RLE record.
     - If `size > 0` (regular record):
       - If fewer than `size` unread bytes remain, reject the input (truncated regular payload).
       - Read `size` bytes as `payload`, advance the cursor by `size` bytes, and append the regular record.

Any valid record starting at `0x454F46` is followed by at least 3 bytes of record data plus the 3-byte `EOF` marker (at least 6 bytes remaining, never 0 or 3), so length-aware end-marker detection is unambiguous and preserves an exact bijection with encoding.

Every non-terminating iteration of Step 2 consumes at least 6 bytes (a 1-byte regular record), so decoding always terminates in finite time. The rejection reasons in parentheses above are informative; implementations MAY choose their own error types, granularity, and rejection order as long as every valid input is accepted and every invalid input is rejected.

### 3.3 Encoding

An encoder MUST emit the 5-byte `PATCH` header, each record encoded per Sections 2.3–2.4 in sequence order, the 3-byte `EOF` marker, and the 3-byte big-endian `truncate` value if present. An encoder MUST reject any patch that violates Section 3.1.

---

## 4. Operations

### 4.1 Applying a Patch

IPS contains no checksums and places no upper bound on the source ROM size.

#### Single-Record Semantics

Applying a well-formed record with `offset`, byte count `len`, and exclusive end `end = offset + len` to a ROM `rom` produces a ROM of length `max(len(rom), end)`. For every byte index `i` in `[0, max(len(rom), end))`:

- If `offset <= i < end`: the byte is `payload[i - offset]` (for a regular record) or `value` (for an RLE record).
- If `i < len(rom)` and (`i < offset` or `i >= end`): the byte `rom[i]` is preserved.
- If `len(rom) <= i < offset`: the byte is `0x00` (zero-filled gap).

#### Full Patch Semantics

Applying a well-formed patch to a source ROM `source` produces a target ROM in two phases:

1. **Sequential record application**: Apply each record in file order from first to last, starting from `source`. Out-of-order and overlapping records are valid; later writes overwrite earlier writes at overlapping indices.
2. **Optional truncation**:
   - If no truncation trailer is present, return the Phase 1 ROM unchanged.
   - If a truncation trailer `truncate` is present and the Phase 1 ROM has length `> truncate`, discard all bytes at indices `>= truncate`. If its length is `<= truncate`, return it unchanged; implementations MUST NOT zero-pad upward to `truncate`.

Let `max_end` be the maximum exclusive end across all records in the patch (or `0` if the patch has no records). The target ROM length is `max(len(source), max_end)` without truncation, and `min(max(len(source), max_end), truncate)` with a truncation trailer.

### 4.2 Creating a Patch

The wire bytes produced when creating an IPS patch from a source ROM `source` and a target ROM `target` are not uniquely determined by the format: patch creators are free to choose RLE thresholds, record-merging heuristics, or overlap strategies.

#### Expressibility Condition

A source ROM `source` and a target ROM `target` are expressible as an IPS patch if and only if both of the following hold:

1. **Shrink limit**: If `len(target) < len(source)`, then `len(target) <= MAX_OFFSET` (`0xFF_FFFF`), so the 24-bit truncation trailer can encode `len(target)`.
2. **High-offset agreement**: For every byte index `i` with `MAX_END <= i < len(target)`, index `i` is also in bounds of `source` (`i < len(source)`) and `source[i] == target[i]`.

Condition 2 implies that a ROM cannot be grown past `MAX_END` (if `len(target) > len(source)` and `len(target) > MAX_END`, then index `len(target) - 1` violates `i < len(source)`). Conversely, if `len(source) == len(target) > MAX_END` and `source` and `target` agree at all indices `>= MAX_END`, the pair is expressible.

#### Patch Creator Contract

For any finite byte sequences `source` and `target`:

1. **Completeness**: Patch creation MUST succeed if and only if `(source, target)` satisfies the expressibility condition above.
2. **Validity**: Every created patch MUST be accepted by decoding (Section 3.2).
3. **Soundness**: Applying the created patch to `source` (Section 4.1) MUST produce `target`.
4. **Sentinel avoidance**: Patch creation MUST NOT emit any record with `offset == 0x454F46`, so created patches remain compatible with streaming decoders that stop unconditionally at `EOF`. When a modification starts at `0x454F46`, the patch creator can cover it from an earlier offset (for example, starting a regular record at `0x454F45` that includes `target[0x454F45]`, splitting if length would exceed `65,535`; an RLE run at `0x454F46` whose byte differs from `target[0x454F45]` can emit a regular record covering at least `[0x454F45, 0x454F47)` before resuming RLE).
5. **Minimal truncation trailer (SHOULD)**: When `len(target) < len(source)`, Soundness already requires emitting a truncation trailer with value `len(target)`. When `len(target) >= len(source)`, the patch creator SHOULD omit the truncation trailer.

Note that when `len(target) > len(source)` with trailing `0x00` bytes, Soundness requires at least one record to end at `len(target)` so application grows the ROM to full size.

---

## 5. Verification Properties

### 5.1 Trusted Specification Core (TCB)

To keep formal verification auditable, a proof of compliance SHOULD formalize only three small definitions as its trusted specification core:

1. **Well-formedness** (Section 3.1): whether an abstract patch satisfies the offset and length bounds.
2. **Encoding** (Section 3.3): the pure mapping from a well-formed abstract patch to wire bytes.
3. **Patch application** (Section 4.1): the pure mapping from a source ROM and a well-formed abstract patch to a target ROM.

Decoding, executable encoding, executable application, patch creation, and the expressibility condition do not need to be trusted; they are verified directly against these three definitions.

### 5.2 Proof Obligations

A formally verified implementation claiming compliance with this specification MUST prove the following theorems against the trusted core. For invalid inputs, correctness requires only that the implementation rejects them (returns an error); specific error variants are outside the scope of formal verification.

All executable operations (`decode`, `encode`, `apply`, and `create`) MUST terminate without panic or arithmetic overflow on every finite input. For in-memory implementations whose byte buffers are bounded by a platform capacity (such as `isize::MAX` in Rust, assuming at least 32-bit `usize` so `MAX_END` is representable), obligations producing an output byte sequence (`encode`, `apply`, and `create`) MAY be conditioned on the required output fitting within that capacity (returning an explicit capacity error otherwise).

1. **Decoder soundness and completeness (bijection)**:
   - Executable decoding succeeds with `patch` on `raw` if and only if `patch` is well-formed and TCB `encode(patch) == raw`.
   - Corollary: decoding rejects every byte sequence that is not the encoding of some well-formed patch, and TCB encoding followed by decoding (and vice versa) is an exact round-trip.
2. **Encoder equivalence and rejection**:
   - Executable encoding succeeds with `raw` on `patch` if and only if `patch` is well-formed and `raw` equals TCB `encode(patch)` (within output capacity).
3. **Application equivalence**:
   - For any well-formed `patch` and source ROM `source`, executable application succeeds with `target` equal to TCB `apply(source, patch)` (within output capacity), without arithmetic overflow or out-of-bounds indexing.
4. **Closed-form output length**:
   - TCB `apply(source, patch)` on a well-formed `patch` yields length `max(len(source), max_end)` (no truncation) or `min(max(len(source), max_end), truncate)` (with truncation `truncate`), where `max_end` is the maximum record end (or `0` if empty).
5. **High-offset preservation**:
   - For any well-formed `patch` without a truncation trailer and `target = TCB apply(source, patch)`, for every index `i >= MAX_END` (`0x100_FFFE`), `i < len(target)` if and only if `i < len(source)`, and whenever `i < len(source)`, `target[i] == source[i]`.
6. **Creation soundness**:
   - Whenever creation succeeds with wire bytes `raw` on `(source, target)`, there exists a well-formed abstract `patch` such that TCB `encode(patch) == raw`, TCB `apply(source, patch) == target`, and no record in `patch` has `offset == 0x454F46`.
7. **Creation completeness and expressibility**:
   - `(source, target)` satisfies the expressibility condition of Section 4.2 if and only if there exists a well-formed patch whose TCB application to `source` yields `target`.
   - If `(source, target)` violates the expressibility condition, creation MUST reject it; if it satisfies the expressibility condition, creation MUST succeed (or, for bounded-memory implementations, return an explicit capacity error only when the creator's output cannot fit within platform capacity).

---

## 6. Ambiguities and Tool Divergences

IPS originated informally in the early 1990s. The widely cited [ZeroSoft specification][zerosoft-ips] omits zero-length RLE behavior, the `EOF` offset collision, zero-fill padding, overlapping records, and the 3-byte truncation extension (documented on [SnesLab][sneslab-ips]).

### 6.1 Reference Comparison Matrix

| Edge Case | [ZeroSoft Spec][zerosoft-ips] | [RomPatcher.js (`RomPatcher.format.ips.js`)][rompatcher-js-ips] | This Specification |
| --- | --- | --- | --- |
| **RLE `rle_size == 0`** | Forbidden ("Any nonzero value") | Accept; writes 0 bytes (quirk: still expands ROM to `offset` if `offset > len(source)`) | Reject |
| **Record at `offset == 0x454F46`** | Unmentioned | Stops only if 0 bytes, 3 bytes, or `'{'` follow; otherwise parses as record | Decoder stops only when 0 or 3 bytes remain (otherwise parses record); patch creation avoids emitting `0x454F46` |
| **3-byte trailer after `EOF`** | Unmentioned | Exact resize (truncates or zero-pads to `truncate`); bug: ignores `truncate == 0` due to JS falsiness | Truncation ceiling, honoring `truncate == 0` |
| **Record extending past `truncate`** | Unmentioned | Resizes to `truncate` before applying records | Allowed; apply records then truncate to `truncate` |
| **Trailing bytes (not 0 or 3) after `EOF`** | Unmentioned | Parses `{...}` as EBP JSON metadata; otherwise continues loop if `offset == 0x454F46` | Continues record loop at `offset == 0x454F46` (rejects EBP `{...}` and any non-record trailer) |
| **Out-of-order / overlapping records** | Unmentioned | Allowed; sequential last-write-wins | Allowed; sequential left-to-right |
| **Gap beyond source ROM size** | Unmentioned | Zero-filled (`0x00`) | Zero-filled (`0x00`) |
| **Source ROM > 16 MiB in apply** | Ambiguous ("2^24-1 bits" typo) | Allowed; untouched tail preserved | Allowed; no input size cap |
| **Max size in create** | Ambiguous | Rejects diffs starting at `>= 0x100_0000` | Exact format expressibility (writes up to `0x100_FFFE`) |

### 6.2 Rationale for Design Choices

1. **Truncation ceiling over exact resize (diverges from [RomPatcher.js][rompatcher-js-ips])**:
   The 3-byte footer originated as SNESTool / Lunar IPS's file-truncation extension ([SnesLab][sneslab-ips]), and standard patch creators only emit it when shrinking a ROM. Treating it as an upper bound matches its documented truncation purpose, avoids silently zero-padding a wrong smaller ROM, and still honors `truncate == 0` (avoiding RomPatcher.js's falsy-zero bug).
2. **Reject `rle_size == 0` (follows [ZeroSoft][zerosoft-ips] over [RomPatcher.js][rompatcher-js-ips])**:
   ZeroSoft explicitly requires a nonzero RLE length, and `0x0000` has historically been conjectured to mean either 0 or 65,536 bytes. Rejecting it removes the ambiguity and ensures every valid record writes at least one byte.
3. **Length-aware `EOF` on decode, avoid `0x454F46` on create (compatible with [RomPatcher.js][rompatcher-js-ips] and streaming patchers)**:
   As shown in Section 3.2, checking whether 0 or 3 bytes remain distinguishes `EOF` unambiguously from a record at `0x454F46` while preserving codec bijection. Avoiding `0x454F46` during patch creation keeps newly generated patches compatible with older streaming patchers that stop unconditionally on `EOF`.
4. **Exact expressibility in creation**:
   Because IPS records can write up to `0x100_FFFE` and leave bytes beyond `0x100_FFFE` untouched when `len(source) == len(target)`, defining creation against Section 4.2 yields an exact necessary-and-sufficient characterization rather than an arbitrary cutoff.

---

## 7. References

- [ZeroSoft IPS Specification][zerosoft-ips]
- [SnesLab — IPS file format][sneslab-ips]
- [RomPatcher.js (`RomPatcher.format.ips.js`)][rompatcher-js-ips]

[zerosoft-ips]: https://zerosoft.zophar.net/ips.php
[sneslab-ips]: https://sneslab.net/wiki/IPS_file_format
[rompatcher-js-ips]: https://github.com/marcrobledo/RomPatcher.js/blob/master/rom-patcher-js/modules/RomPatcher.format.ips.js
