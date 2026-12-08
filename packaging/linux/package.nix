# Starlight as a Nix package. Install with packaging/linux/install-nixos.sh.
# When a package-lock.json changes, update its hash with `prefetch-npm-deps <lock>`.
{ pkgs ? import <nixpkgs> { } }:

let
  inherit (pkgs) lib;
  root = ../..;

  npmDeps = dir: hash: pkgs.fetchNpmDeps {
    name = "starlight-${baseNameOf dir}-npm-deps";
    src = root + "/${dir}";
    inherit hash;
  };
  uiDeps = npmDeps "ui" "sha256-7IBPijMaFNeHFAdyY8gk7SX8ayGbQ+6d9FljLQ+FjBY=";
  sdkDeps = npmDeps "packages/widget-sdk" "sha256-RLYBuWPAJ0EygrMu2PK7HThTHcoK4XtRbnDHxf9g9As=";
  widgetDeps = npmDeps "packages/widgets-builtin" "sha256-b6XfssYcLhAzhoi6Dbs89sroKV/WEf3bfBSRoxfU5C4=";
in
pkgs.rustPlatform.buildRustPackage {
  pname = "starlight";
  version = (lib.importTOML (root + "/Cargo.toml")).workspace.package.version;

  # Without local build outputs, so they neither bloat the store nor leak in.
  src = lib.cleanSourceWith {
    src = root;
    filter = path: type:
      !(builtins.elem (baseNameOf path) [ ".git" "target" "node_modules" "dist" "release" "out" ]
        && type == "directory");
  };
  cargoLock.lockFile = root + "/Cargo.lock";
  cargoBuildFlags = [ "-p" "sl-shell" ];
  doCheck = false;

  nativeBuildInputs = with pkgs; [ pkg-config nodejs wrapGAppsHook4 ];
  buildInputs = with pkgs; [
    gtk4
    webkitgtk_6_0
    openssl
    glib-networking
    gst_all_1.gstreamer
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
    gst_all_1.gst-libav
  ];

  preBuild = ''
    # npm ci from the prefetched cache (the sandbox has no network).
    npmBuild() {
      cp -r "$2" "$TMPDIR/npm-cache" && chmod -R u+w "$TMPDIR/npm-cache"
      npm ci --prefix "$1" --offline --ignore-scripts --no-audit --no-fund --cache "$TMPDIR/npm-cache"
      patchShebangs "$1/node_modules"
      npm --prefix "$1" run "$3"
      rm -rf "$TMPDIR/npm-cache"
    }
    export HOME="$TMPDIR"
    npmBuild ui ${uiDeps} build
    npmBuild packages/widget-sdk ${sdkDeps} build
    npmBuild packages/widgets-builtin ${widgetDeps} pack-all
  '';

  installPhase = ''
    runHook preInstall
    BIN="$(find target -type f -name starlight -path '*release*' | head -n1)" \
      SKIP_BUILD=1 bash packaging/linux/install.sh "$out"
    runHook postInstall
  '';

  meta = {
    description = "Web browser on a canvas of cards";
    mainProgram = "starlight";
    platforms = lib.platforms.linux;
  };
}
