{
  description = "A ROM patching library and CLI";

  inputs = {
    devenv = {
      inputs.nixpkgs.follows = "nixpkgs";
      url = "github:cachix/devenv/main";
    };
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    treefmt-nix = {
      inputs.nixpkgs.follows = "nixpkgs";
      url = "github:numtide/treefmt-nix";
    };
  };

  outputs =
    inputs:
    let
      flakelessEntryPoint = import ./default.nix;
      forAllSystems = f: inputs.nixpkgs.lib.mapAttrs f inputs.self.legacyPackages;
      treefmtEval = forAllSystems (_system: pkgs: inputs.treefmt-nix.lib.evalModule pkgs ./treefmt.nix);
    in
    {
      legacyPackages = inputs.nixpkgs.lib.mapAttrs (
        _system: pkgs: pkgs.extend flakelessEntryPoint.overlay
      ) inputs.nixpkgs.legacyPackages;
      formatter = forAllSystems (system: _pkgs: treefmtEval.${system}.config.build.wrapper);
      checks = forAllSystems (
        system: pkgs:
        pkgs.rompatcher-dx.tests
        // {
          build = pkgs.rompatcher-dx;
          formatting = treefmtEval.${system}.config.build.check inputs.self;
        }
      );
      devShells = forAllSystems (
        system: pkgs: {
          default = inputs.devenv.lib.mkShell {
            inherit inputs pkgs;
            modules = [
              {
                inputsFrom = [ pkgs.rompatcher-dx ];
                languages.rust.enable = true;
                packages = pkgs.lib.filter (pkgs.lib.meta.availableOn pkgs.stdenv.buildPlatform) [
                  pkgs.rompatcher-dx.verus
                  treefmtEval.${system}.config.build.wrapper
                ];
              }
            ];
          };
        }
      );
      overlays.default = flakelessEntryPoint.overlay;
    };
}
