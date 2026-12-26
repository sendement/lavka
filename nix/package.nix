{ lib, rustPlatform, pkg-config, patchelf, makeWrapper, udev, libGL, libxkbcommon, wayland, fontconfig, glib, xdg-utils }:
rustPlatform.buildRustPackage {
  pname = "lavka";
  version = (lib.importTOML ../Cargo.toml).package.version;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../Cargo.toml ../Cargo.lock ../src ../assets ../packaging ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  nativeBuildInputs = [ pkg-config patchelf makeWrapper ];
  buildInputs = [ udev libGL libxkbcommon wayland ];
  doCheck = false; # they look for fonts and stores of an ordinary system
  postInstall = ''
    install -Dm644 packaging/lavka.desktop -t $out/share/applications
    install -Dm644 packaging/lavka.svg -t $out/share/icons/hicolor/scalable/apps
  '';
  # The libraries are loaded while running, not linked.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath [ libGL libxkbcommon wayland ]} $out/bin/lavka
    wrapProgram $out/bin/lavka --suffix PATH : ${lib.makeBinPath [ fontconfig glib xdg-utils ]}
  '';
  meta = { description = "Gamepad-first software store"; platforms = [ "x86_64-linux" ]; mainProgram = "lavka"; };
}
