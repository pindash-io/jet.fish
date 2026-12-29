# Build with: nix-build packaging/nix
{ pkgs ? import <nixpkgs> { overlays = [ (import <rust-overlay>) ]; } }:

let
  rustPlatform = pkgs.makeRustPlatform {
    cargo = pkgs.rust-bin.stable.latest.minimal;
    rustc = pkgs.rust-bin.stable.latest.minimal;
  };

  src = pkgs.lib.cleanSource ../../.;
  version = (builtins.fromTOML (builtins.readFile (src + "/Cargo.toml"))).workspace.package.version;

  # dlopen'd at runtime (fontconfig, xkbcommon, wayland, vulkan), not linked.
  runtimeLibs = [
    pkgs.fontconfig
    pkgs.libxkbcommon
    pkgs.wayland
    pkgs.vulkan-loader
    pkgs.libGL
  ];
in
rustPlatform.buildRustPackage {
  pname = "jetfish";
  inherit version src;

  cargoLock = {
    lockFile = src + "/Cargo.lock";
    allowBuiltinFetchGit = true;
  };

  cargoBuildFlags = [ "--package" "jetfish" ];
  doCheck = false;

  nativeBuildInputs = [
    pkgs.pkg-config
    pkgs.makeWrapper
  ];

  buildInputs = runtimeLibs;

  postFixup = ''
    wrapProgram "$out/bin/jetfish" \
      --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs}
  '';

  meta = with pkgs.lib; {
    description = "A GPU-accelerated terminal emulator.";
    homepage = "https://jet.fish";
    license = with licenses; [ asl20 mit ];
    mainProgram = "jetfish";
    platforms = platforms.linux;
  };
}
