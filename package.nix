{
  lib,
  rustPlatform,
}:
let
  cargoManifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);
in
rustPlatform.buildRustPackage {
  pname = "rompatcher-dx";
  inherit (cargoManifest.workspace.package) version;
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./crates
    ];
  };
  cargoLock.lockFile = ./Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "rompatcher-dx-cli"
  ];
  cargoTestFlags = [ "--workspace" ];

  meta = {
    description = "ROM patching library and CLI";
    homepage = "https://github.com/jtrrll/rompatcher-dx";
    license = lib.licenses.agpl3Only;
    mainProgram = "rompatcher-dx";
    platforms = lib.platforms.unix;
    sourceProvenance = [ lib.sourceTypes.fromSource ];
  };
}
