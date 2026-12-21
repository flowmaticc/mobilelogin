#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Instalador de MobileLogin en un solo comando:
#
#   curl -fsSL https://raw.githubusercontent.com/flowmaticc/mobilelogin/main/install.sh | bash
#
# Descarga el último paquete .deb publicado, comprueba la firma de MobileLogin y su suma
# SHA-256, lo instala con apt (que trae todo lo necesario) y muestra el QR para descargar la
# app de Android. Si la firma falta o no es válida, no instala nada.
#
# Para no ejecutar nada sin comprobarlo antes (recomendado), ver «Instalación verificada»
# en el README: se descarga este script de la publicación y se verifica su firma.
# Desinstalar: sudo apt remove mobilelogin   (sudo apt purge mobilelogin borra también los datos)
set -euo pipefail

REPO="${MOBILELOGIN_REPO:-flowmaticc/mobilelogin}"
# Se averigua primero cuál es la última versión y todo se descarga de ESA versión: GitHub
# resuelve «latest/download/FICHERO» por separado para cada fichero (con caché), y justo
# después de publicar podría mezclar ficheros de dos versiones.
TAG="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")"
TAG="${TAG##*/}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { printf 'Error: no se pudo averiguar la última versión\n' >&2; exit 1; }
BASE="https://github.com/$REPO/releases/download/$TAG"

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
die() { printf '\n\033[31mError:\033[0m %s\n' "$*" >&2; exit 1; }

command -v apt-get >/dev/null || die "este instalador es para Ubuntu o Debian (no se encontró apt)."
command -v curl >/dev/null || die "falta curl: sudo apt install curl"
command -v openssl >/dev/null || die "falta openssl: sudo apt install openssl"
ARCH="$(dpkg --print-architecture)"
[[ "$ARCH" == amd64 ]] || die "de momento solo hay paquete para PC de 64 bits (amd64); este equipo es $ARCH."

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# Clave pública de MobileLogin (la misma que trae el paquete). Huella SHA-256:
# 11f2d674853496cbff2f399cfebbaab44e4ca62b1b6f34fe77449d58c40d4ab2
cat > "$TMP/clave.pem" <<'CLAVE'
-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAwpah3TvKZH2mhznglnRvIsAauF08P0ieOaEwmegzJ0Y=
-----END PUBLIC KEY-----
CLAVE

say "Descargando MobileLogin…"
curl -fL --progress-bar -o "$TMP/mobilelogin_${ARCH}.deb" "$BASE/mobilelogin_${ARCH}.deb"
curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"
curl -fsSL -o "$TMP/SHA256SUMS.sig" "$BASE/SHA256SUMS.sig" || die "la versión publicada no está firmada; no se instala."
openssl pkeyutl -verify -pubin -inkey "$TMP/clave.pem" -rawin -in "$TMP/SHA256SUMS" -sigfile "$TMP/SHA256SUMS.sig" >/dev/null 2>&1 \
  || die "la firma de la publicación no es válida; no se instala."
(cd "$TMP" && grep -x "[0-9a-f]\{64\}  mobilelogin_${ARCH}.deb" SHA256SUMS | sha256sum -c --quiet --status -) \
  || die "la suma SHA-256 del paquete no coincide con la firmada; no se instala."
say "Firma de MobileLogin comprobada."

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
