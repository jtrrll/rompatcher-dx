{
  description = "A ROM patching library and CLI";

  inputs = {
    devenv = {
      inputs.nixpkgs.follows = "nixpkgs";
      url = "github:cachix/devenv/main";
    };
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    inputs:
    let
      flakelessEntryPoint = import ./default.nix;
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      legacyPackages = inputs.nixpkgs.lib.genAttrs systems (
        system:
        import inputs.nixpkgs {
          inherit system;
          overlays = [ flakelessEntryPoint.overlay ];
        }
      );
    in
    {
      inherit legacyPackages;
      checks = inputs.nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = legacyPackages.${system};
        in
        {
          inherit (pkgs.rompatcher-dx.tests) verus;
        }
      );
      devShells = inputs.nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = legacyPackages.${system};
        in
        {
          default = inputs.devenv.lib.mkShell {
            inherit inputs pkgs;
            modules = [
              {
                inputsFrom = [ pkgs.rompatcher-dx ];
                languages.rust.enable = true;
                packages = [ pkgs.rompatcher-dx.verus ];
              }
            ];
          };
        }
      );
      overlays.default = flakelessEntryPoint.overlay;
    };
}
