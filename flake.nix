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
    in
    {
      legacyPackages = inputs.nixpkgs.lib.genAttrs systems (
        system:
        import inputs.nixpkgs {
          inherit system;
          overlays = [ flakelessEntryPoint.overlay ];
        }
      );
      overlays.default = flakelessEntryPoint.overlay;
    };
}
