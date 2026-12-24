#!/bin/bash
# Pruebas automáticas de la app Android en un emulador (adb -s emulator-5554) contra un mobilelogind de pruebas
# que corre en este PC (puerto 47299, `--allow-unattested --simulate-actions --rate-limit 1000`, base y socket en
# $S/run). Requisitos: el móvil del emulador ya vinculado con ese PC, con PIN y una huella dada de alta, y la
# APK de depuración instalada (scripts/emulador/compilar-apk.sh). Ver docs/pruebas-reales.md.
AQUI="$(cd "$(dirname "$0")" && pwd)"
A="${ML_ANDROID_DIR:-/mnt/wd-red-1tb/MobileLogin-Android}"   # SDK, JDK y emulador (fuera del disco del sistema)
S="${ML_PRUEBAS_DIR:-$HOME/.cache/mobilelogin-emulador}"      # binarios (bin/) y servicio de pruebas (run/)
export PATH=$A/sdk/platform-tools:$PATH
E="adb -s emulator-5554"; CTL="$S/bin/mobilelogin-ctl --socket $S/run/ctl.sock"; UI="$AQUI/ui.py"; export UI
ok=0; mal=0
bien() { echo "  ✔ $*"; ok=$((ok+1)); }
fallo() { echo "  ✘ $*"; mal=$((mal+1)); }
touch_finger() { adb -s emulator-5554 emu finger touch 1 >/dev/null 2>&1; }
req() {  # req SALIDA [opciones de ctl test]  → lanza una solicitud en segundo plano
  out=$1; shift
  ( $CTL test --user jose --timeout 60 "$@" > $out 2>&1; echo "rc=$?" >> $out ) &
}
vuelta_inicio() { $E shell input keyevent KEYCODE_HOME; sleep 1; }
espera_pantalla() { "$UI" wait "$1" "${2:-15}" >/dev/null; }

abrir_app() { $E shell am start -n org.mobilelogin.app.debug/org.mobilelogin.app.MainActivity >/dev/null 2>&1; sleep 2; }
ir() { "$UI" tap "$1" >/dev/null; sleep 1; }   # cambia de sección con la barra inferior (Resumen, Mis PC, Actividad, Ajustes)

echo "== T2 · A3: interrumpir la huella NO rechaza, y «Usar la huella» la vuelve a pedir"
abrir_app; req $S/run/t2.out; "$UI" wait "Fingerprint sensor" 15 >/dev/null || fallo "no apareció la huella"
sleep 1; $E shell input keyevent KEYCODE_BACK; sleep 3
grep -q 'rc=' $S/run/t2.out && fallo "cerrar la huella respondió al PC: $(tail -2 $S/run/t2.out | tr '\n' ' ')" || bien "cerrar la huella no responde al PC (sigue pendiente)"
"$UI" has "Usar la huella" && bien "la pantalla sigue abierta con «Usar la huella»" || fallo "no está el botón «Usar la huella»"
"$UI" tap "Usar la huella" >/dev/null; sleep 3; touch_finger; sleep 5
grep -q 'Approved' $S/run/t2.out && bien "tras «Usar la huella», se aprueba" || fallo "no se aprobó: $(tail -2 $S/run/t2.out | tr '\n' ' ')"

echo "== T3 · «No he sido yo» rechaza y queda anotado"
abrir_app; req $S/run/t3.out; "$UI" wait "Fingerprint sensor" 15 >/dev/null || fallo "no apareció la huella"
sleep 1; $E shell input keyevent KEYCODE_BACK; sleep 2
"$UI" tap "No he sido yo" >/dev/null; sleep 4
grep -q 'Denied' $S/run/t3.out && bien "el PC recibe el rechazo" || fallo "no hubo rechazo: $(tail -2 $S/run/t3.out | tr '\n' ' ')"
$CTL audit 2>/dev/null | grep -q request_reported && bien "el PC anota «no he sido yo»" || fallo "el aviso no quedó anotado"

echo "== T4 · A1: una segunda solicitud con la pantalla abierta va a la notificación y a «Por aprobar»"
abrir_app; req $S/run/t4a.out; "$UI" wait "Fingerprint sensor" 15 >/dev/null || fallo "no apareció la primera"
sleep 1; req $S/run/t4b.out; sleep 5
n=$($E shell dumpsys notification --noredact 2>/dev/null | grep -c 'channel=solicitudes'); [ "$n" -ge 1 ] && bien "la segunda solicitud tiene su notificación" || fallo "la segunda solicitud no tiene notificación"
touch_finger; sleep 5
grep -q 'Approved' $S/run/t4a.out && bien "la primera se aprobó" || fallo "la primera no se aprobó: $(tail -2 $S/run/t4a.out | tr '\n' ' ')"
abrir_app
"$UI" has "Por aprobar" && bien "«Por aprobar» enseña la segunda" || fallo "no aparece «Por aprobar»"
"$UI" tap "Revisar y aprobar" >/dev/null; sleep 3; touch_finger; sleep 5
grep -q 'Approved' $S/run/t4b.out && bien "la segunda se aprobó desde «Por aprobar»" || fallo "la segunda no se aprobó: $(tail -2 $S/run/t4b.out | tr '\n' ' ')"

echo "== T5 · A9: sin solicitudes no quedan avisos huérfanos"
sleep 3; abrir_app; sleep 2
n=$($E shell dumpsys notification --noredact 2>/dev/null | grep 'NotificationRecord' | grep -c 'channel=solicitudes'); [ "$n" = 0 ] && bien "no queda ninguna notificación de solicitud" || fallo "quedan $n notificaciones de solicitud"
$E shell dumpsys notification --noredact 2>/dev/null | grep 'NotificationRecord' | grep 'id=1 ' | grep -q 'channel=conexion-ok' && bien "con el PC conectado la notificación permanente usa el canal verde" || fallo "la notificación permanente no usa el canal «conexion-ok»"

echo "== T12 · A2: girar la pantalla con la aprobación abierta vuelve a pedir la huella"
abrir_app; req $S/run/t12.out; "$UI" wait "Fingerprint sensor" 15 >/dev/null || fallo "no apareció la huella"
$E shell wm user-rotation lock 1 >/dev/null 2>&1; sleep 4
"$UI" has "Fingerprint sensor" && bien "tras girar, la huella se pide otra vez" || fallo "tras girar no hay huella"
touch_finger; sleep 5
grep -q 'Approved' $S/run/t12.out && bien "se aprueba después de girar" || fallo "no se aprobó tras girar: $(tail -2 $S/run/t12.out | tr '\n' ' ')"
$E shell wm user-rotation free >/dev/null 2>&1; $E shell wm user-rotation lock 0 >/dev/null 2>&1

echo "== T14 · A4: el registro dice «enviada» y luego «aceptó»"
abrir_app; ir "Actividad"; "$UI" texts | grep -q 'Aprobación enviada' && bien "el registro anota «Aprobación enviada…»" || fallo "no aparece «Aprobación enviada»"
"$UI" texts | grep -q 'aceptó la respuesta' && bien "y «aceptó la respuesta» cuando responde el PC" || fallo "no aparece «aceptó la respuesta»"

echo "== T6 · alias de un PC (pulsación larga)"
abrir_app; ir "Mis PC"; xy=$("$UI" texts >/dev/null; python3 - <<'PY'
import sys; sys.argv=['x','tap']
import os
exec(open(os.environ['UI']).read().split('cmd = sys.argv[1]')[0])
p=[(cx,cy) for t,cx,cy,c in nodes(dump()) if t.startswith('pc-pruebas') or t.startswith('Despacho')]
print(p[0][0],p[0][1]) if p else print('')
PY
)
[ -n "$xy" ] && $E shell input swipe $xy $xy 1200 >/dev/null 2>&1; sleep 2
"$UI" has "Alias de" && bien "la pulsación larga abre el diálogo de alias" || fallo "no se abrió el diálogo de alias"
$E shell input text "Despacho"; sleep 1; "$UI" tap "Guardar" >/dev/null; sleep 2
"$UI" texts | grep -q 'Despacho' && bien "la tarjeta enseña el alias" || fallo "no se ve el alias"
"$UI" texts | grep -q 'pc-pruebas' && bien "y debajo el nombre real" || fallo "no se ve el nombre real"

echo "== T7 · aviso de móvil nuevo en el otro móvil"
$E shell cmd statusbar collapse >/dev/null 2>&1
PAY=$($CTL pair --user jose --addr 127.0.0.1 --json 2>/dev/null)
$S/bin/phone-sim --state $S/run/sim2.json pair --payload "$PAY" --name "Segundo móvil" >/dev/null 2>&1 && bien "se vincula un segundo móvil" || fallo "no se pudo vincular el segundo móvil"
sleep 4
$E shell dumpsys notification --noredact 2>/dev/null | grep -q 'Se ha vinculado un móvil nuevo' && bien "el primer móvil recibe el aviso de móvil nuevo" || fallo "no llegó el aviso de móvil nuevo"

n=$($E shell dumpsys notification --noredact 2>/dev/null | grep 'NotificationRecord' | grep 'org.mobilelogin' | grep -c 'channel=actualizaciones'); [ "$n" = 0 ] && bien "ningún aviso activo usa el canal antiguo con punto" || fallo "hay $n avisos en el canal antiguo «actualizaciones»"

echo; echo "RESULTADO: $ok bien, $mal mal"
