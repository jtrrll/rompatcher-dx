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
  version = "0.2026.12.27.fb52791";
  rustVersion = "1.100.1";
  rustDistDate = "2026-11-27";

  sources = {
    aarch64-darwin = {
      verusPlatform = "arm64-macos";
      verusHash = "sha256-WMftmNraZpmnYUT44WNb83dR0EhnvIyj2ZWRapd5H58=";
      rustTarget = "aarch64-apple-darwin";
      rustHashes = {
        rustc = "sha256-SKSZZWTBq8pMwSf7bEoHT6PzClpOKFQTUkEFB92ZQgE=";
        rust-std = "sha256-gJWhsppOqMySM1FaR6rMdwjC/3mlubkUJCzk3/Fie4Q=";
        cargo = "sha256-ysP1BxdzvOKDVH1wd8ZQN2LUFvMOr2z9sPynZkvRiH8=";
      };
    };
    aarch64-linux = {
      verusPlatform = "arm64-linux";
      verusHash = "sha256-mwcruPWVUnqPCNxTdvDrPCMSoHpZ2PJ+f8R2FnC8nBA=";
      rustTarget = "aarch64-unknown-linux-gnu";
      rustHashes = {
        rustc = "sha256-HBlcZCcE4p2Qj3hOTfaz/ZC8eS+KyKGyIrHfo2yPnkA=";
        rust-std = "sha256-DTEzSSywY+VAc0WPBdxZ1+wFqUT2lC9HhUtq73S27CY=";
        cargo = "sha256-wZlt8YfeaKO2N6IRQkrReYjHju1IMZkGczMIHziYnuk=";
      };
    };
    x86_64-linux = {
      verusPlatform = "x86-linux";
      verusHash = "sha256-ny2CoCtQwYgzfdlY8w7LhJrmwcUgWrlG11GVO98aF6M=";
      rustTarget = "x86_64-unknown-linux-gnu";
      rustHashes = {
        rustc = "sha256-6Ojwp52iOnUmrqNPLaWeluqPUeTvXlo4MfcfQeY6SV4=";
        rust-std = "sha256-J8b/jOfWqWjcmMdODCFKkqHnth18KwJxiQQLxkmkvcE=";
        cargo = "sha256-8KgffqLjI46F+ts7n1vAMRHtNoaXoE3TUFZ/btg21jg=";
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
    platforms = lib.attrNames sources;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
