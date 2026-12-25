{
  description = "Oxify — independent native Spotify client";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      pkgsFor = system: nixpkgs.legacyPackages.${system};
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      oxifyFor = system:
        let
          pkgs = pkgsFor system;
          inherit (pkgs) lib;
          runtimeLibs = with pkgs; [
            alsa-lib
            fontconfig
            freetype
            libGL
            libX11
            libXcursor
            libXi
            libXinerama
            libXrandr
            libxkbcommon
            openssl
            vulkan-loader
            wayland
            zlib
            zstd
          ];
        in
        pkgs.rustPlatform.buildRustPackage {
          pname = "oxify";
          inherit version;
          src = self;

          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "--workspace" ];
          doCheck = false;
          # The build has no repository to ask.
          env.OXIFY_COMMIT = self.shortRev or self.dirtyShortRev or "";

          nativeBuildInputs = with pkgs; [
            pkg-config
            makeWrapper
          ];
          buildInputs = with pkgs; [
            alsa-lib
            fontconfig
            freetype
            libGL
            libX11
            libxkbcommon
            openssl
            vulkan-loader
            wayland
            zlib
            zstd
          ];

          postInstall = ''
            install -Dm644 assets/oxify_logo.png \
              $out/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png
            install -Dm644 packaging/linux/io.github.cynredox.Oxify.desktop \
              $out/share/applications/io.github.cynredox.Oxify.desktop
            install -Dm644 packaging/linux/io.github.cynredox.Oxify.metainfo.xml \
              $out/share/metainfo/io.github.cynredox.Oxify.metainfo.xml

            wrapProgram $out/bin/Oxify \
              --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
          '';

          meta = with lib; {
            description = "Independent native Spotify client with a Liquid Glass UI";
            homepage = "https://github.com/Cynredox/oxify";
            license = with licenses; [ mit cc-by-nc-sa-40 ];
            platforms = platforms.linux;
            mainProgram = "Oxify";
          };
        };
    in
    {
      packages = forAllSystems (system:
        let oxify = oxifyFor system;
        in {
          default = oxify;
          inherit oxify;
        });

      apps = forAllSystems (system:
        let oxify = oxifyFor system;
        in {
          default = {
            type = "app";
            program = "${oxify}/bin/Oxify";
          };
        });

      devShells = forAllSystems (system:
        let
          pkgs = pkgsFor system;
          oxify = oxifyFor system;
        in {
          default = pkgs.mkShell {
            inputsFrom = [ oxify ];
          };
        });

      overlays.default = final: prev: {
        oxify = oxifyFor final.stdenv.hostPlatform.system;
      };
    };
}
