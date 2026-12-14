{
  overlay = final: _prev: {
    rompatcher-dx = final.callPackage ./package.nix { };
  };
}
