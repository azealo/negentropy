{
  description = "Negentropy local UEM appliance development environment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      supportedSystems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f:
        nixpkgs.lib.genAttrs supportedSystems (system:
          f {
            pkgs = import nixpkgs { inherit system; };
            inherit system;
          });
    in
    {
      devShells = forAllSystems ({ pkgs, system }:
        let
          libraries = with pkgs; [
            webkitgtk_4_1
            gtk3
            libsoup_3
            glib
            openssl
            librsvg
            cairo
            pango
            gdk-pixbuf
            atk
            sqlite
            xz
            zlib
            stdenv.cc.cc.lib
          ];
          targetTriple =
            if system == "x86_64-linux" then "x86_64-unknown-linux-gnu"
            else "aarch64-unknown-linux-gnu";
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              rustc
              cargo
              rustfmt
              clippy
              pkg-config
              gobject-introspection
              nodejs_22
              pnpm
              caddy
              podman
              qemu
              OVMF.fd
              ipxe
            ];

            buildInputs = libraries;

            shellHook = ''
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath libraries}:$LD_LIBRARY_PATH"
              export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:$XDG_DATA_DIRS"
              export NEGENTROPY_IPXE_DIR="${pkgs.ipxe}"
              export NEGENTROPY_OVMF_FD="${pkgs.OVMF.fd}/FV/OVMF.fd"
              export NEGENTROPY_CADDY_BIN="${pkgs.caddy}/bin/caddy"
              if [ -d "$PWD/src-tauri" ]; then
                mkdir -p "$PWD/src-tauri/binaries"
                ln -sf "${pkgs.caddy}/bin/caddy" "$PWD/src-tauri/binaries/caddy-${targetTriple}"
              fi
            '';
          };
        });
    };
}
