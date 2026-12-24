#!/usr/bin/env bash
# Prueba de extremo a extremo de la Fase 1 (sin PAM). Se ejecuta en la VM, sin root.
# Arranca un servicio con una base de datos temporal y comprueba con el móvil simulado:
# aprobación, repetición, rechazo, sin móvil, caducidad, otro usuario, firma ajena y revocación.
set -uo pipefail

B="${B:-$HOME/mobilelogin/target/debug}"
T="$(mktemp -d)"
SOCK="$T/ctl.sock" DB="$T/db.sqlite" ST="$T/sim.json" PORT=47299 U="$(whoami)"
FALLOS=0

limpiar() { kill $(jobs -p) 2>/dev/null; wait 2>/dev/null; rm -rf "$T"; }
trap limpiar EXIT

ctl() { "$B/mobilelogin-ctl" --socket "$SOCK" "$@"; }
sim() { "$B/phone-sim" --state "$ST" "$@"; }
bien() { echo "  ✔ $*"; }
mal() { echo "  ✘ $*"; FALLOS=$((FALLOS + 1)); }
titulo() { echo; echo "== $*"; }

"$B/mobilelogind" --db "$DB" --socket "$SOCK" --listen "127.0.0.1:$PORT" --host-name vm-pruebas --allow-unattested --simulate-actions --rate-limit 1000 2>"$T/daemon.log" &
for _ in $(seq 50); do [[ -S "$SOCK" ]] && break; sleep 0.1; done

titulo "1. Emparejamiento"
PAY="$(ctl pair --user "$U" --json)"
sim pair --payload "$PAY" --name "Simulador" && bien "móvil emparejado" || mal "emparejamiento"
sim pair --payload "$PAY" --name "Copia" --state "$T/otro.json" >/dev/null 2>&1 \
  && mal "el mismo QR sirvió dos veces" || bien "el QR no se puede reutilizar"

titulo "2. Aprobación con huella"
sim listen --auto approve --capture "$T/cap.json" --once > "$T/sim1.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 10 && bien "acceso aprobado" || mal "la aprobación no funcionó"
wait $S

titulo "2b. Origen de la solicitud (S1: IP en SSH)"
sim listen --auto approve --once > "$T/sim-origen.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 10 --origin 203.0.113.9 >/dev/null; wait $S
grep -q 'Origen:   203.0.113.9' "$T/sim-origen.log" && bien "el móvil recibe la IP de origen" || mal "el móvil no recibió el origen"
sim listen --auto approve --once > "$T/sim-origen2.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 10 --origin '<script> x' >/dev/null; wait $S
grep -q 'Origen:' "$T/sim-origen2.log" && mal "un origen con caracteres raros llegó al móvil" || bien "un origen no válido se descarta"

titulo "2c. «No he sido yo» (S3)"
sim listen --auto not-me --once > "$T/sim-noyo.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 10 >/dev/null; wait $S
sleep 0.5
ctl audit 2>/dev/null | grep -q 'request_reported' && bien "el PC anota «no he sido yo»" || mal "el aviso no quedó anotado"

titulo "3. Repetición de una firma capturada"
sim replay --file "$T/cap.json" && bien "repetición rechazada" || mal "¡la repetición fue aceptada!"

titulo "4. Rechazo en el móvil"
sim listen --auto deny --once > "$T/sim2.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 10 && mal "un rechazo dio acceso" || bien "acceso denegado"
wait $S

titulo "5. Sin móvil conectado"
INI=$(date +%s)
ctl test --user "$U" --timeout 10 && mal "acceso sin móvil" || true
(( $(date +%s) - INI <= 2 )) && bien "responde al instante para pasar a la contraseña" || mal "tardó demasiado sin móvil"

titulo "6. Caducidad"
sim listen --auto ignore > "$T/sim3.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 3 && mal "acceso sin respuesta" || bien "la solicitud caduca y no da acceso"
kill $S; wait $S 2>/dev/null

titulo "7. Firma antigua aplicada a una solicitud nueva y pendiente"
sim listen --auto approve --once --reuse-signature "$T/cap.json" > "$T/sim4.log" & S=$!
sleep 0.5
ctl test --user "$U" --timeout 3 && mal "¡una firma antigua dio acceso!" || bien "acceso denegado"
wait $S && mal "el PC aceptó la firma antigua" || bien "el PC rechazó la firma antigua: $(grep -o 'rechazada (.*)' "$T/sim4.log")"

titulo "8. El móvil no aprueba a otro usuario"
sim listen --auto approve --once > "$T/sim5.log" 2>&1 & S=$!
sleep 0.5
ctl test --user root --timeout 3 && mal "aprobó acceso a root" || bien "no hay móvil para root: denegado"
kill $S 2>/dev/null; wait $S 2>/dev/null

titulo "8b. Acciones desde el móvil (con huella)"
sim action lock > "$T/acc1.log" 2>&1 && bien "bloquear pantalla: aceptada con la clave de la huella" || mal "bloquear: $(cat "$T/acc1.log")"
sim action lock --conn-key > "$T/acc2.log" 2>&1 \
  && mal "¡una acción firmada sin huella fue aceptada!" || bien "firmada con la clave sin huella: rechazada"
sim action logout --twice > "$T/acc3.log" 2>&1 \
  && mal "¡la misma firma se aceptó dos veces!" || bien "la misma firma no sirve dos veces"
grep -q "ACEPTADA" "$T/acc3.log" && bien "  (la primera sí se aceptó)" || mal "la primera firma de cierre de sesión no se aceptó"
sim activity | grep -q "action_lock" && bien "la actividad del móvil muestra la acción" || mal "la actividad no muestra la acción"

titulo "8c. Redes de confianza"
if ctl networks | grep -q "Red actual: desconocida"; then
  bien "(sin puerta de enlace en este equipo: se omite)"
else
  ctl trust-network --label "Red de pruebas" >/dev/null && bien "red actual añadida a las de confianza" || mal "no se pudo añadir la red"
  sim activity >/dev/null 2>&1 && bien "en una red de confianza, el móvil se atiende" || mal "rechazado en una red de confianza"
  if command -v sqlite3 >/dev/null; then
    # Otra red: se sustituye la lista por un router que no es el actual y se reinicia el servicio.
    kill %1 2>/dev/null; wait %1 2>/dev/null
    sqlite3 "$DB" "UPDATE meta SET value='[{\"id\":\"02:00:00:00:00:01\",\"label\":\"otra\",\"added_at\":0}]' WHERE key='trusted_networks'"
    "$B/mobilelogind" --db "$DB" --socket "$SOCK" --listen "127.0.0.1:$PORT" --host-name vm-pruebas --allow-unattested --simulate-actions --rate-limit 1000 2>>"$T/daemon.log" &
    for _ in $(seq 50); do [[ -S "$SOCK" ]] && break; sleep 0.1; done; sleep 0.3
    sim activity >/dev/null 2>&1 && mal "¡se atendió al móvil fuera de las redes de confianza!" || bien "fuera de las redes de confianza, el móvil no se atiende"
    ctl untrust-network 02:00:00:00:00:01 >/dev/null
    sim activity >/dev/null 2>&1 && bien "sin redes de confianza, vuelve a atenderse en cualquier red" || mal "no se atiende tras quitar las redes"
  fi
fi

titulo "U4. «Contraseña y móvil»: espera a que reconecte el móvil"
# Se usa el servicio principal: aquí el móvil simulado está vinculado pero no conectado.
t0=$SECONDS
ctl test --user "$U" --timeout 20 --require >/dev/null 2>&1
dt=$(( SECONDS - t0 ))
(( dt >= 8 )) && bien "con móvil vinculado y desconectado, espera un margen (${dt} s)" || mal "no esperó a la reconexión (${dt} s)"
( sleep 3; sim listen --auto approve --once > "$T/sim-u4.log" ) & S=$!
t0=$SECONDS
ctl test --user "$U" --timeout 20 --require >/dev/null 2>&1; r=$?
wait $S
(( r == 0 )) && bien "si el móvil reconecta durante la espera (a los 3 s), se aprueba" || mal "no aprobó tras la reconexión (código $r)"

titulo "9. Revocación"
DEV="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["device_id"])' "$ST")"
sim listen --auto approve > "$T/sim6.log" 2>&1 & S=$!
sleep 0.5
ctl revoke "$DEV" && bien "dispositivo revocado"
sleep 0.3
kill -0 $S 2>/dev/null && mal "la conexión del móvil revocado sigue abierta" || bien "se cerró la conexión del móvil revocado"
ctl test --user "$U" --timeout 3 && mal "un móvil revocado dio acceso" || bien "sin acceso tras revocar"
sim listen --auto approve --once >/dev/null 2>&1 && mal "el móvil revocado pudo reconectar" || bien "el móvil revocado no puede reconectar"

titulo "10. PC impostor (otro certificado en otra dirección)"
"$B/mobilelogind" --db "$T/impostor.sqlite" --socket "$T/ctl2.sock" --listen "127.0.0.1:$((PORT - 1))" --allow-unattested 2>/dev/null &
for _ in $(seq 50); do [[ -S "$T/ctl2.sock" ]] && break; sleep 0.1; done
python3 - "$ST" "$T/sim-impostor.json" "$((PORT - 1))" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); s["port"] = int(sys.argv[3])
json.dump(s, open(sys.argv[2], "w"))
PY
SALIDA="$("$B/phone-sim" --state "$T/sim-impostor.json" listen --auto approve --once 2>&1)"
grep -q "certificado del PC no coincide" <<<"$SALIDA" \
  && bien "el móvil se niega a hablar con un PC que no es el emparejado" \
  || mal "el móvil aceptó un PC impostor: $SALIDA"

titulo "11. Cliente sin cifrar"
RESP="$(timeout 3 bash -c "exec 3<>/dev/tcp/127.0.0.1/$PORT; printf '{\"type\":\"login\",\"device_id\":\"x\",\"proof\":\"x\"}\n' >&3; cat <&3" 2>/dev/null | head -c 200 | tr -d '\0')"
grep -q "server_hello" <<<"$RESP" \
  && mal "el servicio habló en claro: $RESP" \
  || bien "el servicio no responde nada legible sin TLS"
grep -q "TLS rechazado" "$T/daemon.log" && bien "el servicio registró el intento sin TLS" || mal "no quedó registro del intento sin TLS"

titulo "12. Servicio en modo normal: exige atestación de hardware"
# APK de pruebas con una huella de firma «oficial», para que el rechazo sea por la atestación.
mkdir -p "$T/apk" && echo "apk de pruebas" > "$T/apk/MobileLogin.apk"
printf '{"version_name": "0", "version_code": 0, "sha256": "%s", "signer_sha256": "%s"}\n' \
  "$(sha256sum "$T/apk/MobileLogin.apk" | cut -d' ' -f1)" "$(printf '07%.0s' $(seq 32))" > "$T/apk/apk.json"
"$B/mobilelogind" --db "$T/estricto.sqlite" --socket "$T/ctl3.sock" --listen "127.0.0.1:$((PORT - 2))" --apk-dir "$T/apk" 2>/dev/null &
for _ in $(seq 50); do [[ -S "$T/ctl3.sock" ]] && break; sleep 0.1; done
PAY3="$("$B/mobilelogin-ctl" --socket "$T/ctl3.sock" pair --user "$U" --json)"
SALIDA="$("$B/phone-sim" --state "$T/sim-estricto.json" pair --payload "$PAY3" 2>&1)"
grep -q "no envió la atestación" <<<"$SALIDA" \
  && bien "un móvil sin atestación de hardware no se puede emparejar" \
  || mal "se emparejó un móvil sin atestación: $SALIDA"

titulo "13. Sin la firma oficial de la app (falta apk.json): no se vincula ningún móvil"
"$B/mobilelogind" --db "$T/sinfirma.sqlite" --socket "$T/ctl4.sock" --listen "127.0.0.1:$((PORT - 3))" --apk-dir "$T/no-existe" 2>/dev/null &
for _ in $(seq 50); do [[ -S "$T/ctl4.sock" ]] && break; sleep 0.1; done
PAY4="$("$B/mobilelogin-ctl" --socket "$T/ctl4.sock" pair --user "$U" --json)"
SALIDA="$("$B/phone-sim" --state "$T/sim-sinfirma.json" pair --payload "$PAY4" 2>&1)"
grep -q "falta apk.json" <<<"$SALIDA" \
  && bien "sin la huella de la firma oficial, el PC no vincula" \
  || mal "se vinculó sin conocer la firma oficial: $SALIDA"

titulo "S3. Límite de solicitudes por minuto"
"$B/mobilelogind" --db "$T/db5.sqlite" --socket "$T/ctl5.sock" --listen "127.0.0.1:$((PORT + 5))" --host-name vm-pruebas --allow-unattested --rate-limit 3 2>>"$T/daemon.log" &
for _ in $(seq 50); do [[ -S "$T/ctl5.sock" ]] && break; sleep 0.1; done
for i in 1 2 3; do "$B/mobilelogin-ctl" --socket "$T/ctl5.sock" test --user "$U" --timeout 3 >/dev/null 2>&1; done
SALIDA="$("$B/mobilelogin-ctl" --socket "$T/ctl5.sock" test --user "$U" --timeout 3 2>&1)"
grep -q "demasiadas solicitudes" <<<"$SALIDA" \
  && bien "la solicitud número 4 en un minuto se rechaza sin molestar al móvil" \
  || mal "no hubo límite: $SALIDA"

titulo "Auditoría"
ctl audit --limit 60

echo
if (( FALLOS == 0 )); then echo "RESULTADO: todas las pruebas correctas"; else echo "RESULTADO: $FALLOS prueba(s) fallida(s)"; fi
exit $(( FALLOS > 0 ))
