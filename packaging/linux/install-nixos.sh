#!/usr/bin/env bash
# Builds Starlight and installs (or updates) it in your Nix profile. No sudo.
# Uninstall: nix profile remove starlight
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
echo "==> compilando (la primera vez tarda unos minutos)"
out="$(nix-build "$here/package.nix" --no-out-link)"

echo "==> instalando en tu perfil"
if nix profile list --json | grep -q '"starlight"'; then
    nix profile remove starlight
fi
nix profile add "$out" 2> /dev/null || nix profile install "$out"
echo "Listo: abre «Starlight» desde el menú o escribe: starlight"
