#!/usr/bin/env bash
# Builds a .deb (Ubuntu 24.04+ / Debian 13+) into packaging/linux/out/.
# Run it on such a system: the binary links against the system's libraries.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n1)"
arch="$(dpkg --print-architecture)"
out="$root/packaging/linux/out"
pkg="$out/starlight_${version}_${arch}"

rm -rf "$pkg"
DESTDIR="$pkg" "$root/packaging/linux/install.sh" /usr
mkdir -p "$pkg/DEBIAN"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: starlight
Version: $version
Architecture: $arch
Maintainer: bagpotato <https://github.com/bagpotato/Starlight>
Section: web
Priority: optional
Depends: libc6, libgtk-4-1, libwebkitgtk-6.0-4, glib-networking, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good
Recommends: gstreamer1.0-plugins-bad, gstreamer1.0-libav
Description: Starlight web browser
 Browse the web on a canvas of cards.
CONTROL
dpkg-deb --build --root-owner-group "$pkg" "$pkg.deb"
echo "Listo: $pkg.deb"
