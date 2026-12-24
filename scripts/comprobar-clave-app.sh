#!/usr/bin/env bash
# La clave pública con que la app del móvil comprueba las versiones de GitHub (GithubUpdate.SIGNING_KEY_HEX) debe ser
# exactamente la de packaging/clave-actualizaciones.pem, la que usa el PC. Si se cambia una, hay que cambiar la otra.
set -euo pipefail
cd "$(dirname "$0")/.."
pem="$(openssl pkey -pubin -in packaging/clave-actualizaciones.pem -outform DER | tail -c 32 | xxd -p -c 64)"
app="$(sed -n 's/.*SIGNING_KEY_HEX = "\([0-9a-f]\{64\}\)".*/\1/p' android/app/src/main/kotlin/org/mobilelogin/app/GithubUpdate.kt)"
[[ -n "$app" && "$pem" == "$app" ]] && echo "Las claves coinciden: $pem" || { echo "LAS CLAVES NO COINCIDEN: pem=$pem app=$app" >&2; exit 1; }
