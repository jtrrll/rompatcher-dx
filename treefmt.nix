{ pkgs, ... }:
let
  cargoDeps = pkgs.rustPlatform.importCargoLock {
    lockFile = ./Cargo.lock;
  };
  cargoHome = pkgs.writeTextDir "config.toml" ''
    [net]
    offline = true

    [source.crates-io]
    replace-with = "vendored-sources"

    [source.vendored-sources]
    directory = "${cargoDeps}"
  '';
  clippy = pkgs.writeShellApplication {
    name = "treefmt-clippy";
    runtimeInputs = [
      pkgs.cargo
      pkgs.clippy
      pkgs.rustc
      pkgs.stdenv.cc
    ];
    text = ''
      export CARGO_HOME="${cargoHome}"
      export CARGO_NET_OFFLINE="true"
      export CARGO_TARGET_DIR="''${CARGO_TARGET_DIR:-''${TMPDIR:-/tmp}/rompatcher-dx-treefmt-clippy}"
      exec cargo clippy --offline --workspace --all-targets
    '';
  };
in
{
  projectRootFile = "flake.nix";

  programs = {
    actionlint.enable = true;
    deadnix.enable = true;
    statix.enable = true;
    nixfmt = {
      enable = true;
      priority = 1;
    };
    rustfmt.enable = true;
    taplo.enable = true;
    rumdl-format.enable = true;
    yamlfmt.enable = true;
  };

  settings.formatter.clippy = {
    command = "${clippy}/bin/treefmt-clippy";
    includes = [ "*.rs" ];
  };
}
