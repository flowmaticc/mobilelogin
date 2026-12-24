#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Instalador de MobileLogin en un solo comando:
#
#   curl -fsSL https://raw.githubusercontent.com/flowmaticc/mobilelogin/main/install.sh | bash
#
# Descarga el último paquete publicado (.deb para Debian/Ubuntu, .rpm para Fedora/RHEL/
# openSUSE), comprueba la firma de MobileLogin y su suma SHA-256, lo instala con el gestor
# de paquetes del sistema y muestra el QR para descargar la app de Android. Si la firma
# falta o no es válida, no instala nada. Funciona también en servidores sin escritorio.
#
# Para no ejecutar nada sin comprobarlo antes (recomendado), ver «Instalación verificada»
# en el README: se descarga este script de la publicación y se verifica su firma.
# Desinstalar: sudo apt remove mobilelogin  ·  sudo dnf remove mobilelogin  ·  sudo zypper remove mobilelogin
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

# Gestor de paquetes y nombre del paquete de este sistema.
if command -v apt-get >/dev/null && command -v dpkg >/dev/null; then
  PM=apt; ARCH="$(dpkg --print-architecture)"; PKG="mobilelogin_${ARCH}.deb"
elif command -v dnf >/dev/null; then
  PM=dnf; ARCH="$(uname -m)"; PKG="mobilelogin_${ARCH}.rpm"
elif command -v zypper >/dev/null; then
  PM=zypper; ARCH="$(uname -m)"; PKG="mobilelogin_${ARCH}.rpm"
else
  die "no se reconoce el gestor de paquetes (apt, dnf o zypper). Ver «Otras distribuciones» en el README."
fi
command -v curl >/dev/null || die "falta curl"
command -v openssl >/dev/null || die "falta openssl"
[[ "$ARCH" == amd64 || "$ARCH" == x86_64 ]] || die "de momento solo hay paquete para PC de 64 bits (x86_64); este equipo es $ARCH."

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
curl -fL --progress-bar -o "$TMP/$PKG" "$BASE/$PKG"
curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"
curl -fsSL -o "$TMP/SHA256SUMS.sig" "$BASE/SHA256SUMS.sig" || die "la versión publicada no está firmada; no se instala."
openssl pkeyutl -verify -pubin -inkey "$TMP/clave.pem" -rawin -in "$TMP/SHA256SUMS" -sigfile "$TMP/SHA256SUMS.sig" >/dev/null 2>&1 \
  || die "la firma de la publicación no es válida; no se instala."
(cd "$TMP" && grep -x "[0-9a-f]\{64\}  $PKG" SHA256SUMS | sha256sum -c --quiet --status -) \
  || die "la suma SHA-256 del paquete no coincide con la firmada; no se instala."
say "Firma de MobileLogin comprobada."

say "Instalando (se pedirá tu contraseña)…"
# Sin pantalla de inicio gráfica (servidor): sin las dependencias recomendadas de escritorio.
if [[ -x /usr/sbin/gdm3 || -x /usr/sbin/gdm || -x /usr/bin/gdm ]]; then MIN=0; else MIN=1; fi
case "$PM" in
  apt) sudo apt-get install -y $([[ $MIN == 1 ]] && echo --no-install-recommends) "$TMP/$PKG" ;;
  dnf) sudo dnf install -y $([[ $MIN == 1 ]] && echo --setopt=install_weak_deps=False) "$TMP/$PKG" ;;
  # El paquete ya está verificado con la firma de MobileLogin (no lleva firma GPG de RPM).
  zypper) sudo zypper --non-interactive install --allow-unsigned-rpm $([[ $MIN == 1 ]] && echo --no-recommends) "$TMP/$PKG" ;;
esac

# Copia del paquete instalado: el actualizador la usa para volver atrás si una versión futura no arranca.
case "$PM" in
  apt) INST="$(dpkg-query -W -f='${Version}' mobilelogin 2>/dev/null)" ;;
  *) INST="$(rpm -q --qf '%{VERSION}' mobilelogin 2>/dev/null)" ;;
esac
if [[ -n "${INST:-}" ]]; then
  sudo install -d -m 700 /var/lib/mobilelogin/update/last-good \
    && sudo sh -c 'rm -f "$1"/*; cp "$2" "$1/$3" && printf "%s\n" "$4" > "$1/version"' _ \
      /var/lib/mobilelogin/update/last-good "$TMP/$PKG" "$PKG" "$INST" || true
fi

say "¡Instalado!"
echo "1. Instala la app en tu Android escaneando este código con la cámara:"
/usr/sbin/mobilelogin-ctl qr "$BASE/MobileLogin.apk"
echo "   ($BASE/MobileLogin.apk)"
echo
if [[ -x /usr/bin/mobilelogin-settings ]] && [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
  echo "2. En el PC abre «Inicio de sesión con el móvil» (en el menú de aplicaciones),"
  echo "   pulsa «Añadir móvil» y escanea el QR desde la app."
  echo "3. En «Dónde usar el móvil», activa los sitios que quieras. Tu contraseña seguirá funcionando siempre."
else
  # Servidor o sesión sin escritorio: todo desde la terminal.
  echo "2. Vincula el móvil: sudo mobilelogin-ctl pair --user $(id -un)"
  echo "   (muestra un QR en la terminal; escanéalo desde la app con «Vincular un PC»)."
  echo "3. Elige dónde usarlo: sudo mobilelogin-gdm on sudo   (o ssh, all; «strict» = contraseña y móvil)."
fi

if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]] && command -v gtk-launch >/dev/null; then
  (gtk-launch org.mobilelogin.Settings >/dev/null 2>&1 &) || true
fi
