#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Pruebas de la comprobación de firma del actualizador (mobilelogin-update --check-signed),
# con claves de prueba desechables: nunca con la clave real.
#   scripts/prueba-firma.sh
set -euo pipefail
cd "$(dirname "$0")/.."
UPD=packaging/mobilelogin-update
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
ARCH="$(dpkg --print-architecture)"
DEB="mobilelogin_${ARCH}.deb"

openssl genpkey -algorithm ed25519 -out "$T/priv.pem" 2>/dev/null
openssl pkey -in "$T/priv.pem" -pubout -out "$T/pub.pem"
openssl genpkey -algorithm ed25519 -out "$T/otra.pem" 2>/dev/null
openssl pkey -in "$T/otra.pem" -pubout -out "$T/otra.pub.pem"

# Publicación de prueba correcta en $1.
make_release() {
  rm -rf "$1" && mkdir -p "$1"
  head -c 4096 /dev/urandom > "$1/$DEB"
  echo "app" > "$1/MobileLogin.apk"
  (cd "$1" && sha256sum "$DEB" MobileLogin.apk > SHA256SUMS)
  openssl pkeyutl -sign -rawin -inkey "$T/priv.pem" -in "$1/SHA256SUMS" -out "$1/SHA256SUMS.sig"
}

fails=0
expect() { # expect ok|rechazo DESCRIPCIÓN DIR [CLAVE]
  local want="$1" what="$2" dir="$3" key="${4:-$T/pub.pem}" got
  if "$UPD" --check-signed "$dir" "$key" >/dev/null 2>&1; then got=ok; else got=rechazo; fi
  if [[ "$got" == "$want" ]]; then
    echo "  bien: $what → $got"
  else
    echo "  MAL:  $what → $got (se esperaba $want)"; fails=$((fails + 1))
  fi
}

R="$T/r"
make_release "$R"; expect ok "paquete y firma válidos" "$R"

make_release "$R"; printf 'x' >> "$R/$DEB"
expect rechazo "paquete modificado después de firmar" "$R"

make_release "$R"
head -c 4096 /dev/urandom > "$R/$DEB"
(cd "$R" && sha256sum "$DEB" MobileLogin.apk > SHA256SUMS)
expect rechazo "paquete y SHA256SUMS cambiados (sin volver a firmar)" "$R"

make_release "$R"; echo "# añadido" >> "$R/SHA256SUMS"
expect rechazo "SHA256SUMS modificado" "$R"

make_release "$R"; rm "$R/SHA256SUMS.sig"
expect rechazo "firma ausente" "$R"

make_release "$R"; head -c 64 /dev/urandom > "$R/SHA256SUMS.sig"
expect rechazo "firma inválida" "$R"

make_release "$R"; : > "$R/SHA256SUMS.sig"
expect rechazo "firma vacía" "$R"

make_release "$R"
openssl pkeyutl -sign -rawin -inkey "$T/otra.pem" -in "$R/SHA256SUMS" -out "$R/SHA256SUMS.sig"
expect rechazo "firmado con otra clave" "$R"

make_release "$R"; expect rechazo "clave pública equivocada" "$R" "$T/otra.pub.pem"
make_release "$R"; expect rechazo "clave pública ausente" "$R" "$T/no-existe.pem"

make_release "$R"; rm "$R/$DEB"
expect rechazo "descarga incompleta (falta el paquete)" "$R"

make_release "$R"; head -c 100 "$R/$DEB" > "$R/x" && mv "$R/x" "$R/$DEB"
expect rechazo "paquete truncado" "$R"

# Un SHA256SUMS firmado que no menciona el paquete (p. ej., de otra arquitectura).
make_release "$R"
(cd "$R" && sha256sum MobileLogin.apk > SHA256SUMS)
openssl pkeyutl -sign -rawin -inkey "$T/priv.pem" -in "$R/SHA256SUMS" -out "$R/SHA256SUMS.sig"
expect rechazo "el SHA256SUMS firmado no lista el paquete" "$R"

# Nombre parecido: «xmobilelogin_amd64.deb» no debe valer por «mobilelogin_amd64.deb».
make_release "$R"
cp "$R/$DEB" "$R/x$DEB"
(cd "$R" && sha256sum "x$DEB" > SHA256SUMS && head -c 64 /dev/zero | sha256sum | sed "s/-\$/$DEB/" >> SHA256SUMS)
openssl pkeyutl -sign -rawin -inkey "$T/priv.pem" -in "$R/SHA256SUMS" -out "$R/SHA256SUMS.sig"
expect rechazo "la suma firmada es de otro fichero con nombre parecido" "$R"

# Ningún secreto en la salida: la clave privada no aparece en lo que imprime el actualizador.
make_release "$R"
out="$("$UPD" --check-signed "$R" "$T/pub.pem" 2>&1 || true)"
if grep -q "PRIVATE" <<<"$out"; then echo "  MAL:  la salida contiene material privado"; fails=$((fails + 1)); fi

if (( fails == 0 )); then echo "RESULTADO: todas las pruebas de firma correctas"; else echo "RESULTADO: $fails fallos"; exit 1; fi
