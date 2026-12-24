#!/usr/bin/env bash
# Pruebas del actualizador (packaging/mobilelogin-update): actualización buena, versión que no arranca
# (vuelta atrás a la anterior), versión ya fallida que no se repite, sin copia previa con «contraseña y
# móvil» activado, y sin Internet. Todo con órdenes de pega (curl, apt-get, systemctl…): no instala nada.
# Como root, en una VM (el actualizador exige root y escribe en /run).
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
cd "$(dirname "$0")/.."
U="$PWD/packaging/mobilelogin-update"
D="$(mktemp -d)"; trap 'rm -rf "$D"' EXIT
fallos=0
chk() { if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }

# Clave y paquetes de prueba (.deb mínimos reales, para que dpkg-deb los lea)
openssl genpkey -algorithm ed25519 -out "$D/k.pem" 2>/dev/null; openssl pkey -in "$D/k.pem" -pubout -out "$D/pub.pem" 2>/dev/null
for v in 1.0.0 1.0.1 1.0.2 1.0.3; do
  mkdir -p "$D/pkg/$v/DEBIAN" "$D/rel/v$v"
  printf 'Package: mobilelogin\nVersion: %s\nArchitecture: amd64\nMaintainer: t <t@t>\nDescription: prueba\n' "$v" > "$D/pkg/$v/DEBIAN/control"
  dpkg-deb -b "$D/pkg/$v" "$D/rel/v$v/mobilelogin_amd64.deb" >/dev/null 2>&1
  (cd "$D/rel/v$v" && sha256sum mobilelogin_amd64.deb > SHA256SUMS \
    && openssl pkeyutl -sign -inkey "$D/k.pem" -rawin -in SHA256SUMS -out SHA256SUMS.sig 2>/dev/null)
done
echo '{"repo": "test/repo"}' > "$D/project.json"

# Órdenes de pega
mkdir "$D/bin"
cat > "$D/bin/curl" <<'SH'
#!/bin/bash
D="$ML_TEST_DIR"; out=""; url=""
while [[ $# -gt 0 ]]; do case "$1" in -o) out="$2"; shift 2;; http*) url="$1"; shift;; *) shift;; esac; done
[[ -e "$D/offline" ]] && exit 6
case "$url" in
  *api.github.com*) src="$D/latest.json" ;;
  *releases/download/*) src="$D/rel/${url#*releases/download/}" ;;
  *) exit 22 ;;
esac
[[ -f "$src" ]] || exit 22
if [[ -n "$out" ]]; then cp "$src" "$out"; else cat "$src"; fi
SH
cat > "$D/bin/dpkg-query" <<'SH'
#!/bin/bash
cat "$ML_TEST_DIR/installed"
SH
cat > "$D/bin/dpkg" <<'SH'
#!/bin/bash
echo amd64
SH
cat > "$D/bin/apt-get" <<'SH'
#!/bin/bash
D="$ML_TEST_DIR"; f="${@: -1}"; echo "$*" >> "$D/apt.log"
new="$(dpkg-deb --show --showformat='${Version}' "$f")"; old="$(cat "$D/installed")"
if [[ "$new" != "$old" && "$(printf '%s\n%s\n' "$new" "$old" | sort -V | head -n1)" == "$new" && "$*" != *--allow-downgrades* ]]; then exit 100; fi
echo "$new" > "$D/installed"
[[ "$new" == "$(cat "$D/bad" 2>/dev/null)" ]] && echo bad > "$D/health" || echo ok > "$D/health"
SH
cat > "$D/bin/systemctl" <<'SH'
#!/bin/bash
[[ "$(cat "$ML_TEST_DIR/health")" == ok ]]
SH
cat > "$D/bin/sleep" <<'SH'
#!/bin/bash
exit 0
SH
cat > "$D/ctl" <<'SH'
#!/bin/bash
[[ "$(cat "$ML_TEST_DIR/health")" == ok ]]
SH
cat > "$D/gdm" <<'SH'
#!/bin/bash
cat "$ML_TEST_DIR/gdm.out" 2>/dev/null
SH
chmod +x "$D"/bin/* "$D/ctl" "$D/gdm"

run() {  # run LATEST  → ejecuta el actualizador; el código de salida queda en $rc
  echo "{\"tag_name\": \"v$1\"}" > "$D/latest.json"
  PATH="$D/bin:$PATH" ML_TEST_DIR="$D" ML_PUBKEY="$D/pub.pem" ML_PROJECT_JSON="$D/project.json" \
    ML_CTL="$D/ctl" ML_GDM="$D/gdm" ML_STATE="$D/state" bash "$U" --now > "$D/out" 2>&1; rc=$?
}
inst() { cat "$D/installed"; }
reset() { rm -rf "$D/state" "$D/apt.log" "$D/offline" "$D/bad" "$D/gdm.out"; echo "$1" > "$D/installed"; echo ok > "$D/health"; }
seed() { mkdir -p "$D/state/last-good"; cp "$D/rel/v$1/mobilelogin_amd64.deb" "$D/state/last-good/"; echo "$1" > "$D/state/last-good/version"; }

echo "-- ya al día"
reset 1.0.0; run 1.0.0
chk "al día: no instala nada" 0 "$(grep -c . "$D/apt.log" 2>/dev/null || echo 0)"

echo "-- actualización buena"
reset 1.0.0; run 1.0.1
chk "instala la 1.0.1" 1.0.1 "$(inst)"
chk "guarda la 1.0.1 como último bueno" 1.0.1 "$(cat "$D/state/last-good/version")"
chk "sale con 0" 0 "$rc"

echo "-- versión que no arranca: vuelta atrás"
reset 1.0.1; seed 1.0.1; echo 1.0.2 > "$D/bad"; run 1.0.2
chk "queda instalada la 1.0.1" 1.0.1 "$(inst)"
chk "el servicio vuelve a responder" ok "$(cat "$D/health")"
chk "anota la 1.0.2 como fallida" 1.0.2 "$(cat "$D/state/failed-version")"
chk "la vuelta atrás permite versiones anteriores" 1 "$(grep -c -- '--allow-downgrades' "$D/apt.log")"
chk "sale con error para avisar" 1 "$rc"
echo "-- esa versión no se repite sola"
: > "$D/apt.log"; run 1.0.2
chk "no vuelve a instalar la 1.0.2" 0 "$(grep -c . "$D/apt.log")"
echo "-- una más nueva sí"
run 1.0.3
chk "instala la 1.0.3" 1.0.3 "$(inst)"
chk "borra la marca de fallo" no "$([[ -e "$D/state/failed-version" ]] && echo si || echo no)"

echo "-- sin copia previa y con «contraseña y móvil»: no se actualiza solo"
reset 1.0.0; echo 'sudo strict' > "$D/gdm.out"; run 1.0.1
chk "no instala" 0 "$(grep -c . "$D/apt.log" 2>/dev/null || echo 0)"
chk "sigue la 1.0.0" 1.0.0 "$(inst)"
chk "avisa con error" 1 "$rc"

echo "-- sin copia previa y sin estricto: instala, y si falla lo dice"
reset 1.0.0; echo 1.0.1 > "$D/bad"; run 1.0.1
chk "dice que no puede volver atrás" 1 "$(grep -c 'no hay copia' "$D/out")"

echo "-- sin Internet"
reset 1.0.0; touch "$D/offline"; run 1.0.1
chk "sale con 75 (el servicio reintenta a los 10 min)" 75 "$rc"

[[ $fallos -eq 0 ]] && echo "TODO CORRECTO" || { echo "HAY FALLOS"; exit 1; }
