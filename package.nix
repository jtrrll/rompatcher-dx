{
  callPackage,
  lib,
  rustPlatform,
  stdenv,
}:
let
  cargoManifest = lib.importTOML ./Cargo.toml;
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./LICENSE
      ./crates
    ];
  };
  verus = callPackage ./verus.nix { };
  verusCheck = stdenv.mkDerivation {
    pname = "rompatcher-dx-verus";
    inherit (cargoManifest.workspace.package) version;
    inherit src;
    cargoDeps = rustPlatform.importCargoLock {
      lockFile = ./Cargo.lock;
    };
    nativeBuildInputs = [
      rustPlatform.cargoSetupHook
      verus
    ];
    dontConfigure = true;
    buildPhase = ''
      runHook preBuild
      cargo-verus verus verify --offline --package rompatcher-dx
      runHook postBuild
    '';
    installPhase = ''
      runHook preInstall
      touch "$out"
      runHook postInstall
    '';
  };
in
rustPlatform.buildRustPackage {
  pname = "rompatcher-dx";
  inherit (cargoManifest.workspace.package) version;
  inherit src;
  cargoLock.lockFile = ./Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "rompatcher-dx-cli"
  ];
  cargoTestFlags = [ "--workspace" ];

  passthru = {
    inherit verus;
    tests = lib.optionalAttrs (lib.meta.availableOn stdenv.buildPlatform verus) {
      verus = verusCheck;
    };
  };

  meta = {
    description = "ROM patching library and CLI";
    homepage = "https://github.com/jtrrll/rompatcher-dx";
    license = lib.licenses.agpl3Only;
    mainProgram = "rompatcher-dx";
    platforms = lib.platforms.unix ++ lib.platforms.windows;
    sourceProvenance = [ lib.sourceTypes.fromSource ];
  };
}
