{
  lib,
  stdenv,
  fetchurl,
  fetchzip,
  makeWrapper,
  autoPatchelfHook,
  darwin,
  zlib,
}:
let
  version = "0.2026.11.02.8bf68ee";
  rustVersion = "1.99.1";
  rustDistDate = "2026-10-15";

  sources = {
    aarch64-darwin = {
      verusPlatform = "arm64-macos";
      verusHash = "sha256-QIlKURRpQNPWIiIU/3YGmhMd6NVIpEj1R7RdCvKTDz8=";
      rustTarget = "aarch64-apple-darwin";
      rustHashes = {
        rustc = "sha256-I5SKCpwWL9KVLe+z+wRixE6Pz9Gkq4onSh4b2yz4EKM=";
        rust-std = "sha256-/nnWq1oDId4mRjmZ2MESuK0+r7y8+CLWaiMAtF3eEDE=";
        cargo = "sha256-aF5WPZTbHwA/+l9YMUOe7AJWm5lQtphnlTyCEyacHq8=";
      };
    };
    aarch64-linux = {
      verusPlatform = "arm64-linux";
      verusHash = "sha256-oPeng3aQhXtbC3hf+MG/uTlR5yL4udF1ZYzC/rse8F4=";
      rustTarget = "aarch64-unknown-linux-gnu";
      rustHashes = {
        rustc = "sha256-rNzf4Jrh8QOqmit/iJA6lYi8LpkoivEOb79VFOLknyU=";
        rust-std = "sha256-4lZoR3CD1qnduHub65wAdCIl84IzzLS/ujr6egdCf1I=";
        cargo = "sha256-UVaDLgwSVOm0mnntq9xtTDXzL4/BzzynAPJo/5YIerA=";
      };
    };
    x86_64-linux = {
      verusPlatform = "x86-linux";
      verusHash = "sha256-m7u6bXGFeis39gpBlD5o3z4Btl1/CpbYuog03tzmKQA=";
      rustTarget = "x86_64-unknown-linux-gnu";
      rustHashes = {
        rustc = "sha256-L/Bf+cCKkIYef25AZbQKi4dGO0V2GG/WE4ccPjfyCR8=";
        rust-std = "sha256-EJsHQiW/W56jggiQh2v99O0WGtv6+UsrS1mEyF7l2Vg=";
        cargo = "sha256-U/NSGUlATVle+walXBLFZY1O0cdVZvM9PVFOrr5wvYo=";
      };
    };
  };

  source =
    sources.${stdenv.hostPlatform.system}
      or (throw "Unsupported system for Verus: ${stdenv.hostPlatform.system}");

  fetchRustComponent =
    component:
    fetchurl {
      url = "https://static.rust-lang.org/dist/${rustDistDate}/${component}-${rustVersion}-${source.rustTarget}.tar.xz";
      hash = source.rustHashes.${component};
    };

  rustToolchain = stdenv.mkDerivation {
    pname = "verus-rust-toolchain";
    version = rustVersion;

    srcs = [
      (fetchRustComponent "rustc")
      (fetchRustComponent "rust-std")
      (fetchRustComponent "cargo")
    ];

    sourceRoot = ".";

    nativeBuildInputs = lib.optionals stdenv.hostPlatform.isLinux [
      autoPatchelfHook
    ];

    buildInputs = lib.optionals stdenv.hostPlatform.isLinux [
      stdenv.cc.cc.lib
      zlib
    ];

    dontConfigure = true;
    dontBuild = true;
    dontStrip = true;

    installPhase = ''
      runHook preInstall

      mkdir -p "$out"
      for dir in rustc-* rust-std-* cargo-*; do
        sh "$dir/install.sh" --prefix="$out" --disable-ldconfig
      done

      runHook postInstall
    '';
  };
in
stdenv.mkDerivation {
  pname = "verus";
  inherit version;

  src = fetchzip {
    url = "https://github.com/verus-lang/verus/releases/download/release/${version}/verus-${version}-${source.verusPlatform}.zip";
    hash = source.verusHash;
  };

  nativeBuildInputs = [
    makeWrapper
  ]
  ++ lib.optionals stdenv.hostPlatform.isLinux [
    autoPatchelfHook
  ]
  ++ lib.optionals stdenv.hostPlatform.isDarwin [
    darwin.autoSignDarwinBinariesHook
  ];

  buildInputs = lib.optionals stdenv.hostPlatform.isLinux [
    stdenv.cc.cc.lib
    rustToolchain
  ];

  appendRunpaths = lib.optionals stdenv.hostPlatform.isLinux [
    "${rustToolchain}/lib"
  ];

  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;

  installPhase = ''
    runHook preInstall

    mkdir -p "$out/libexec/verus" "$out/bin"
    cp -a ./* "$out/libexec/verus/"
    rm -f "$out/libexec/verus/macos_allow_gatekeeper.sh"

    ${lib.optionalString stdenv.hostPlatform.isDarwin ''
      chmod u+w "$out/libexec/verus/rust_verify"
      install_name_tool -add_rpath "${rustToolchain}/lib" "$out/libexec/verus/rust_verify"
    ''}

    makeWrapper "$out/libexec/verus/verus" "$out/bin/verus" \
      --set VERUS_USE_RUSTUP 0 \
      --set VERUS_Z3_PATH "$out/libexec/verus/z3" \
      --prefix PATH : "${rustToolchain}/bin"

    makeWrapper "$out/libexec/verus/cargo-verus" "$out/bin/cargo-verus" \
      --set VERUS_USE_RUSTUP 0 \
      --set VERUS_Z3_PATH "$out/libexec/verus/z3" \
      --set CARGO "${rustToolchain}/bin/cargo" \
      --set RUSTC "${rustToolchain}/bin/rustc" \
      --prefix PATH : "${rustToolchain}/bin"

    runHook postInstall
  '';

  meta = {
    description = "Verified Rust for low-level systems code";
    homepage = "https://github.com/verus-lang/verus";
    license = lib.licenses.mit;
    mainProgram = "verus";
    platforms = builtins.attrNames sources;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
