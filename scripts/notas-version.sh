#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Pone como descripción de una versión de «Releases» lo que dice CHANGELOG.md para ella.
#
#   scripts/notas-version.sh vX.Y.Z          (una versión, borrador o publicada)
#   scripts/notas-version.sh --todas         (todas las que tengan sección en CHANGELOG.md)
#
# Va ANTES de scripts/firmar-version.sh: añade la sección a CHANGELOG.md, ejecuta esto sobre el
# borrador y después firma y publica. No toca los ficheros de la versión ni su firma.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
REPO="${MOBILELOGIN_REPO:-flowmaticc/mobilelogin}"

notas() {  # notas vX.Y.Z → cuerpo en stdout (sección del CHANGELOG + pie fijo)
  local tag="$1" sec
  sec="$(awk -v t="## $tag" '$0 == t { f = 1; next } /^## / { f = 0 } f' "$HERE/CHANGELOG.md" | sed '/./,$!d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}')"
  [[ -n "$sec" ]] || { echo "CHANGELOG.md no tiene sección para $tag" >&2; return 1; }
  printf '%s\n\n---\n' "$sec"
  printf 'Instalación en el PC: `curl -fsSL https://raw.githubusercontent.com/%s/main/install.sh | bash` (o la instalación verificada del README). ' "$REPO"
  printf 'App de Android: `MobileLogin.apk` (o escanea el QR que muestra la app del PC). '
  printf '`SHA256SUMS.sig` es la firma Ed25519 de `SHA256SUMS` con la clave de MobileLogin (huella 11f2d674…c40d4ab2).\n'
}

poner() {
  local tag="$1"
  notas "$tag" > "$HERE/.notas-$tag.tmp"
  gh release edit "$tag" --repo "$REPO" --notes-file "$HERE/.notas-$tag.tmp" >/dev/null
  rm -f "$HERE/.notas-$tag.tmp"
  echo "Notas puestas en $tag"
}

case "${1:-}" in
  --todas) grep -oE '^## v[0-9]+\.[0-9]+\.[0-9]+' "$HERE/CHANGELOG.md" | cut -c4- | while read -r t; do poner "$t"; done ;;
  v[0-9]*.[0-9]*.[0-9]*) poner "$1" ;;
  *) echo "uso: $0 vX.Y.Z | --todas" >&2; exit 2 ;;
esac
