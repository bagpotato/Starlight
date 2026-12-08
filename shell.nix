# Linux development environment for Starlight (NixOS / Nix).
#
#   nix-shell            # enter the shell
#   cargo run -p sl-linux
#
# On other distros install the equivalents: Rust stable (>= 1.85), pkg-config,
# GTK 4 (libgtk-4-dev), WebKitGTK 6.0 (libwebkitgtk-6.0-dev), OpenSSL, Node.js 20+.
{ pkgs ? import <nixpkgs> { } }:

pkgs.mkShell {
  name = "starlight-linux";
  nativeBuildInputs = with pkgs; [
    cargo
    rustc
    clippy
    rustfmt
    pkg-config
    nodejs
  ];
  buildInputs = with pkgs; [
    gtk4
    webkitgtk_6_0
    openssl
    glib-networking # TLS for WebKit's network process
    gst_all_1.gstreamer # media playback in web pages
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
  ];
  # WebKit needs the GIO TLS module at runtime.
  GIO_EXTRA_MODULES = "${pkgs.glib-networking}/lib/gio/modules";
}
