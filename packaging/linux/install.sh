#!/usr/bin/env bash
# Builds Starlight for Linux and installs it into a prefix (FHS layout):
#
#   <prefix>/bin/starlight
#   <prefix>/share/starlight/ui/                 (built UI)
#   <prefix>/share/starlight/widgets-builtin/    (factory widgets, if packed)
#   <prefix>/share/applications/io.github.bagpotato.Starlight.desktop
#   <prefix>/share/icons/hicolor/{scalable,512x512}/apps/io.github.bagpotato.Starlight.*
#
# Usage: packaging/linux/install.sh [prefix]     (default: ~/.local)
#        DESTDIR=/tmp/pkg packaging/linux/install.sh /usr    (for distro packages)
#        SKIP_BUILD=1 ...                                    (reuse existing builds)
#
# Needs: cargo, npm, pkg-config, gtk4 and webkitgtk-6.0 development files
# (Debian/Ubuntu: libgtk-4-dev libwebkitgtk-6.0-dev; Fedora: gtk4-devel webkitgtk6.0-devel;
#  Arch: gtk4 webkitgtk-6.0). On NixOS run it inside `nix-shell`.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
prefix="${1:-$HOME/.local}"
dest="${DESTDIR:-}${prefix}"
app_id="io.github.bagpotato.Starlight"

if [[ "${SKIP_BUILD:-0}" != 1 ]]; then
    echo "==> UI"
    npm --prefix "$root/ui" ci
    npm --prefix "$root/ui" run build
    if [[ -f "$root/packages/widgets-builtin/package.json" ]]; then
        echo "==> widgets de fábrica"
        # The widgets import the SDK's built output.
        npm --prefix "$root/packages/widget-sdk" ci
        npm --prefix "$root/packages/widget-sdk" run build
        npm --prefix "$root/packages/widgets-builtin" ci
        npm --prefix "$root/packages/widgets-builtin" run pack-all
    fi
    echo "==> binario"
    cargo build --release -p sl-shell --manifest-path "$root/Cargo.toml"
fi

echo "==> instalando en $dest"
install -Dm755 "${BIN:-$root/target/release/starlight}" "$dest/bin/starlight"
rm -rf "$dest/share/starlight/ui"
mkdir -p "$dest/share/starlight"
cp -r "$root/ui/dist" "$dest/share/starlight/ui"
# (No `compgen`: the Nix build shell lacks it.)
widgets=("$root"/packages/widgets-builtin/release/*.slw)
if [[ -f "${widgets[0]}" ]]; then
    rm -rf "$dest/share/starlight/widgets-builtin"
    install -Dm644 -t "$dest/share/starlight/widgets-builtin" "${widgets[@]}"
fi
install -Dm644 "$root/packaging/linux/$app_id.desktop" "$dest/share/applications/$app_id.desktop"
install -Dm644 "$root/brand/source/starlight-mark.svg" "$dest/share/icons/hicolor/scalable/apps/$app_id.svg"
install -Dm644 "$root/brand/web/app-icon-512.png" "$dest/share/icons/hicolor/512x512/apps/$app_id.png"

if [[ -z "${DESTDIR:-}" ]]; then
    command -v update-desktop-database > /dev/null && update-desktop-database -q "$prefix/share/applications" || true
    command -v gtk-update-icon-cache > /dev/null && gtk-update-icon-cache -qtf "$prefix/share/icons/hicolor" || true
fi
echo "Listo: $dest/bin/starlight"
