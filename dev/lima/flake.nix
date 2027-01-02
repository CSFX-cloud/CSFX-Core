{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-25.11";
    nixos-lima = {
      url = "github:nixos-lima/nixos-lima/v0.2.2";
      flake = false;
    };
    csfx-infra = {
      url = "github:CSFX-cloud/CSFX-Infra";
      flake = false;
    };
  };

  outputs = { nixpkgs, nixos-lima, csfx-infra, ... }:
    let
      siteBuilderPlaceholder = {
        amd64 = {
          url = "https://invalid.example/site-builder-amd64";
          sha256 = "0000000000000000000000000000000000000000000000000000000000000000";
        };
        arm64 = {
          url = "https://invalid.example/site-builder-arm64";
          sha256 = "0000000000000000000000000000000000000000000000000000000000000000";
        };
      };

      versions = nixpkgs.lib.recursiveUpdate
        { csfx.controlPlane.site-builder = siteBuilderPlaceholder; }
        (import "${csfx-infra}/versions.nix");

      infraModules = map (path: "${csfx-infra}/modules/${path}.nix") [
        "agent/csfx-agent"
        "control-plane/csfx-cp"
        "storage/csfx-garage"
        "node/csfx-setup"
        "cluster/csfx-cluster"
        "cluster/csfx-openbao"
        "control-plane/csfx-ingress"
        "registry/csfx-site-registry"
      ];

      mkNode = arch: hostName: singleNode: nixpkgs.lib.nixosSystem {
        system = "${arch}-linux";
        specialArgs = { inherit versions; };
        modules = infraModules ++ [
          "${nixos-lima}/lima.nix"
          (import ./dev.nix { inherit hostName singleNode; })
        ];
      };

      mkNodes = arch: prefix: singleNode: hostNames: nixpkgs.lib.listToAttrs (map
        (hostName: nixpkgs.lib.nameValuePair "${arch}-${prefix}${hostName}" (mkNode arch hostName singleNode))
        hostNames);
    in
    {
      nixosConfigurations = nixpkgs.lib.mergeAttrsList (map
        (arch: mkNodes arch "" true [ "cp1" "w1" "w2" ] // mkNodes arch "ha-" false [ "cp1" "cp2" "cp3" ])
        [ "aarch64" "x86_64" ]);
    };
}
