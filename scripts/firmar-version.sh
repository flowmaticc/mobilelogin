#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Firma y publica una versión que el CI dejó como BORRADOR (release.yml).
#
#   scripts/firmar-version.sh vX.Y.Z [CLAVE_PRIVADA]
#
# 1. Descarga todos los ficheros del borrador y comprueba que cada uno coincide con el
#    SHA256SUMS y que no sobra ni falta ninguno.
# 2. Comprueba que el .deb es «mobilelogin X.Y.Z» y que lleva la clave pública del repositorio.
# 3. Firma el SHA256SUMS (Ed25519) con la clave privada, que NO está en GitHub (va en un USB),
#    verifica la firma con la clave pública del repositorio, la sube y publica la versión.
#
# Hasta que este script termina, la versión no se ofrece a nadie: un borrador no aparece en
# «latest» y el actualizador de los PC exige la firma.
# Por defecto la clave se busca en cualquier USB montado, con el nombre de abajo.
set -euo pipefail

TAG="${1:?uso: $0 vX.Y.Z [CLAVE_PRIVADA]}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "La etiqueta debe ser vX.Y.Z" >&2; exit 2; }
VERSION="${TAG#v}"
REPO="${MOBILELOGIN_REPO:-flowmaticc/mobilelogin}"
HERE="$(cd "$(dirname "$0")/.." && pwd)"
PUB="$HERE/packaging/clave-actualizaciones.pem"
NAME="MobileLogin - clave de firma de actualizaciones (NO COMPARTIR).txt"
KEY="${2:-}"
if [[ -z "$KEY" ]]; then
  KEY="$(find /run/media/"$USER" /media/"$USER" -maxdepth 2 -name "$NAME" 2>/dev/null | head -n1 || true)"
fi
[[ -n "$KEY" && -r "$KEY" ]] || { echo "No encuentro la clave privada. Conecta el USB o indica la ruta." >&2; exit 1; }

die() { echo "ERROR: $*" >&2; exit 1; }

# La clave privada tiene que corresponder a la pública que llevan los paquetes.
cmp -s <(openssl pkey -in "$KEY" -pubout 2>/dev/null) "$PUB" \
  || die "la clave privada no corresponde a packaging/clave-actualizaciones.pem"

[[ "$(gh release view "$TAG" --repo "$REPO" --json isDraft --jq .isDraft)" == true ]] \
  || die "$TAG no es un borrador (¿ya está publicada?)"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
gh release download "$TAG" --repo "$REPO" --dir "$TMP" --pattern '*'
cd "$TMP"
[[ ! -e SHA256SUMS.sig ]] || die "el borrador ya tiene firma; bórrala a mano si quieres volver a firmar"
[[ -s SHA256SUMS ]] || die "falta SHA256SUMS"

# Cada fichero listado existe y coincide; no hay ficheros sin listar.
sha256sum -c --quiet SHA256SUMS || die "algún fichero no coincide con SHA256SUMS"
listed="$(awk '{print $2}' SHA256SUMS | sort)"
present="$(ls -1 | grep -vx SHA256SUMS | sort)"
[[ "$listed" == "$present" ]] || die "los ficheros del borrador no son exactamente los de SHA256SUMS"
for f in mobilelogin_amd64.deb mobilelogin_x86_64.rpm MobileLogin.apk install.sh; do
  grep -qx "[0-9a-f]\{64\}  $f" SHA256SUMS || die "falta $f en SHA256SUMS"
done

# El paquete es la versión anunciada y lleva la misma clave pública.
[[ "$(dpkg-deb --show --showformat='${Package} ${Version}' mobilelogin_amd64.deb)" == "mobilelogin $VERSION" ]] \
  || die "el paquete no es mobilelogin $VERSION"
mkdir deb && dpkg-deb -x mobilelogin_amd64.deb deb
cmp -s deb/usr/share/mobilelogin/clave-actualizaciones.pem "$PUB" \
  || die "el paquete no lleva la clave pública de este repositorio"
cmp -s install.sh "$HERE/install.sh" || echo "Aviso: install.sh del borrador difiere del de esta copia local"
rm -rf deb

openssl pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS -out SHA256SUMS.sig
openssl pkeyutl -verify -pubin -inkey "$PUB" -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig >/dev/null \
  || die "la firma recién hecha no se verifica"

gh release upload "$TAG" SHA256SUMS.sig --repo "$REPO"
gh release edit "$TAG" --repo "$REPO" --draft=false --latest
echo "Publicada y firmada: $TAG"
