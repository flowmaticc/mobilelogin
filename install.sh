#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Instalador de MobileLogin en un solo comando:
#
#   curl -fsSL https://raw.githubusercontent.com/flowmaticc/mobilelogin/main/install.sh | bash
#
# Descarga el último paquete .deb publicado, comprueba su suma SHA-256, lo instala con
# apt (que trae todo lo necesario) y muestra el QR para descargar la app de Android.
# Desinstalar: sudo apt remove mobilelogin   (sudo apt purge mobilelogin borra también los datos)
set -euo pipefail

REPO="${MOBILELOGIN_REPO:-flowmaticc/mobilelogin}"
BASE="https://github.com/$REPO/releases/latest/download"

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
die() { printf '\n\033[31mError:\033[0m %s\n' "$*" >&2; exit 1; }

command -v apt-get >/dev/null || die "este instalador es para Ubuntu o Debian (no se encontró apt)."
command -v curl >/dev/null || die "falta curl: sudo apt install curl"
ARCH="$(dpkg --print-architecture)"
[[ "$ARCH" == amd64 ]] || die "de momento solo hay paquete para PC de 64 bits (amd64); este equipo es $ARCH."

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

say "Descargando MobileLogin…"
curl -fL --progress-bar -o "$TMP/mobilelogin_${ARCH}.deb" "$BASE/mobilelogin_${ARCH}.deb"
curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"
(cd "$TMP" && grep " mobilelogin_${ARCH}.deb\$" SHA256SUMS | sha256sum -c --quiet -) \
  || die "la suma SHA-256 del paquete no coincide; no se instala."

say "Instalando (se pedirá tu contraseña)…"
sudo apt-get install -y "$TMP/mobilelogin_${ARCH}.deb"

say "¡Instalado!"
echo "1. Instala la app en tu Android escaneando este código con la cámara:"
/usr/sbin/mobilelogin-ctl qr "$BASE/MobileLogin.apk"
echo "   ($BASE/MobileLogin.apk)"
echo
echo "2. En el PC abre «Inicio de sesión con el móvil» (en el menú de aplicaciones),"
echo "   pulsa «Añadir móvil» y escanea el QR desde la app."
echo "3. En «Dónde usar el móvil», activa los sitios que quieras. Tu contraseña seguirá funcionando siempre."

if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]] && command -v gtk-launch >/dev/null; then
  (gtk-launch org.mobilelogin.Settings >/dev/null 2>&1 &) || true
fi
