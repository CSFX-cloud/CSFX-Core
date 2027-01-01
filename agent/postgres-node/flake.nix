{
  description = "CSFX PostgreSQL node image";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-25.11";

  outputs = { nixpkgs, ... }:
    let
      inherit (nixpkgs) lib;
      majors = [ "17" "18" ];
      systems = [ "x86_64-linux" "aarch64-linux" ];

      imageFor = system: major: import ./image.nix {
        pkgs = nixpkgs.legacyPackages.${system};
        inherit major;
      };
    in
    {
      packages = lib.genAttrs systems (system:
        lib.listToAttrs (map
          (major: lib.nameValuePair "pg${major}" (imageFor system major))
          majors));
    };
}
