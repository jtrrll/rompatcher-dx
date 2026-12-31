# rompatcher-dx

A fast, formally verified ROM patching library.

## Supported Formats

| Format | Status | Module | Specification |
| --- | --- | --- | --- |
| **IPS** | Implemented and verified | `rompatcher_dx::ips` | [specs/ips.md](specs/ips.md) |
| **UPS** | Implemented and verified | `rompatcher_dx::ups` | [specs/ups.md](specs/ups.md) |
| **BPS** | Specified | - | [specs/bps.md](specs/bps.md) |
| **VCDIFF** | Specified | - | [specs/vcdiff.md](specs/vcdiff.md) |

## Exposed Functionality

Each implemented format module exposes the same core API:

- **`decode(raw: &[u8]) -> Result<Patch, PatchError>`**: parses and validates bytes into a `Patch` (also `Patch::try_from`).
- **`encode(patch: &Patch) -> Result<Vec<u8>, PatchError>`**: serializes a `Patch` to its canonical bytes (also `Vec::<u8>::try_from`).
- **`apply(source: &[u8], patch: &Patch) -> Result<Vec<u8>, PatchError>`**: applies a patch to a ROM.
- **`create(source: &[u8], target: &[u8]) -> Result<Vec<u8>, PatchError>`**: diffs two ROMs into encoded patch bytes.

## Formal Verification

All executable code is verified with [Verus](https://github.com/verus-lang/verus).

### Trusted Computing Base (TCB)

Only the declarative specs, CRC-32 hashing, and toolchain are trusted:

- **Format specs**: human-readable specs in [`specs/`](specs/) and their pure-math Verus models (`ips::spec`, `ups::spec`).
- **Primitive specs**: bit-by-bit CRC-32/ISO-HDLC (`spec_crc32`) and bijective base-128 VLV (`spec_encode_vlv`).
- **Checksum implementation**: [`crc32fast`](https://crates.io/crates/crc32fast) (assumed equivalent to `spec_crc32`).
- **Toolchain**: `rustc`, Verus, `vstd`, and Z3.

All other executable code (codecs, appliers, diff encoders, VLV codec) is machine-checked against these specs. Specific `PatchError` variants are outside the proofs; `Ok` vs `Err` soundness and completeness are proven.

### Proven Properties

- **Codec bijection**: `encode` matches `spec_encode`; `decode` succeeds iff the input is the canonical encoding of a unique well-formed patch.
- **Apply**: matches `spec_apply` byte-for-byte, failing iff the spec rejects the input or the output exceeds `isize::MAX`.
- **Create**: emits valid patch bytes transforming `source` into `target`, failing only when the pair is not expressible in the format or exceeds platform capacity.
- **Reversibility (UPS)**: proven for every patch produced by `ups::create`, unconditionally for same-size/growing patches, and generally whenever truncated tail bytes match the patch's XOR mask.
- **Primitives**: variable-length integer codec is proven equivalent to its reference spec.
- **Safety**: `#![forbid(unsafe_code)]`, with Verus proving no panics, arithmetic overflow, or out-of-bounds indexing.

Re-run the proofs with Nix:

```sh
nix build --print-build-logs .#checks.$(nix eval --raw --impure --expr builtins.currentSystem).verus
```

## Usage

### Rust Library

Add `rompatcher-dx` to `Cargo.toml`:

```rust
use rompatcher_dx::{ips, ups};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = b"Hello, world!";
    let target = b"Hello, Verus!";

    // IPS
    let ips_bytes = ips::create(source, target)?;
    let ips_patch = ips::decode(&ips_bytes)?;
    assert_eq!(ips::apply(source, &ips_patch)?, target);

    // UPS (forward and reverse)
    let ups_bytes = ups::create(source, target)?;
    let ups_patch = ups::decode(&ups_bytes)?;
    assert_eq!(ups::apply(source, &ups_patch)?, target);
    assert_eq!(ups::apply(target, &ups_patch)?, source);

    Ok(())
}
```

### CLI

Prebuilt binaries are on [GitHub Releases](https://github.com/jtrrll/rompatcher-dx/releases), or run via Nix (`nix run github:jtrrll/rompatcher-dx#rompatcher-dx -- --help`). Output is written to `stdout`.

```sh
# Apply one or more patches (format auto-detected, or set with --format)
rompatcher-dx apply source.rom patch.ips > target.rom
rompatcher-dx apply source.rom first.ips second.ups > target.rom
rompatcher-dx apply --format ups target.rom patch.ups > source.rom

# Create a patch
rompatcher-dx create --format ips source.rom target.rom > patch.ips
rompatcher-dx create --format ups source.rom target.rom > patch.ups
```

## License

[AGPL-3.0-only](LICENSE)
