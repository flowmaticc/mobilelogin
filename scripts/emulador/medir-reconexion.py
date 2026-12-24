#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Mide cuánto tarda un móvil REAL (por USB) en volver a estar conectado a un mobilelogind de pruebas del PC.

Uso: ML_SERIAL=<serie adb> ML_PC_IP=<IP del PC en la wifi> scripts/emulador/medir-reconexion.py demonio [segundos caído]
                                                                                       | wifi
Necesita la app de depuración (org.mobilelogin.app.debug) ya vinculada con ese servicio (docs/pruebas-reales.md), con
`mobilelogind --allow-unattested --listen 0.0.0.0:47299 --advertise <IP>` y su anuncio mDNS (mobilelogin-mdns --id … --port 47299),
y ver los intentos del móvil con `adb logcat -s MobileLogin`.
"""
#!/usr/bin/env python3
"""Mide cuántos segundos tarda el móvil (A7) en estar «conectado» en el servicio de pruebas tras una acción."""
import json, subprocess, sys, time, os
S = os.environ.get("ML_PRUEBAS_DIR", os.path.expanduser("~/.cache/mobilelogin-emulador"))   # bin/ (ctl, mobilelogind) y run7/ (servicio de pruebas)
A = os.environ.get("ML_ANDROID_DIR", "/mnt/wd-red-1tb/MobileLogin-Android")
ADB = [A + "/sdk/platform-tools/adb", "-s", os.environ["ML_SERIAL"]]   # el móvil por USB (adb devices)
CTL = [S + "/bin/mobilelogin-ctl", "--socket", S + "/run7/ctl.sock"]
def conectado():
    try:
        out = subprocess.run(CTL + ["devices", "--json"], capture_output=True, text=True, timeout=4).stdout
        return any(d.get("connected") and not d.get("revoked_at") for d in json.loads(out))
    except Exception:
        return False
def logins():
    try:
        out = subprocess.run(CTL + ["audit", "--json", "--limit", "500"], capture_output=True, text=True, timeout=4).stdout
        return sum(1 for e in json.loads(out) if e["event"] == "device_connected")
    except Exception:
        return None
def esperar_nuevo(n0, max_s=180):
    t0 = time.time()
    while time.time() - t0 < max_s:
        n = logins()
        if n is not None and n > n0: return time.time() - t0
        time.sleep(0.2)
    return None
def esperar(max_s=180):
    t0 = time.time()
    while time.time() - t0 < max_s:
        if conectado(): return time.time() - t0
        time.sleep(0.4)
    return None
def daemon_pids():
    return subprocess.run(["pgrep", "-f", "mobilelogind --db " + S + "/run7"], capture_output=True, text=True).stdout.split()
def reanunciar():
    """Como en el PC real, mobilelogin-mdns se reinicia junto con el servicio y anuncia otra vez el equipo."""
    subprocess.run(["pkill", "-f", "mobilelogin-mdns --id"])
    info = json.loads(subprocess.run(CTL + ["info", "--json"], capture_output=True, text=True).stdout)
    subprocess.Popen(["setsid", "nohup", "/usr/sbin/mobilelogin-mdns", "--id", info["host_id"], "--pin", info["tls_pin"],
        "--name", "pc-pruebas-a7", "--port", "47299"], stdout=open(S + "/run7/mdns.log", "a"), stderr=subprocess.STDOUT)
def arrancar_demonio():
    subprocess.Popen(["setsid", "nohup", S + "/bin/mobilelogind", "--db", S + "/run7/db.sqlite", "--socket", S + "/run7/ctl.sock",
        "--listen", "0.0.0.0:47299", "--advertise", os.environ.get("ML_PC_IP", "192.168.1.106"), "--host-name", "pc-pruebas-a7", "--allow-unattested",
        "--simulate-actions", "--rate-limit", "1000"], stdout=open(S + "/run7/daemon.log", "a"), stderr=subprocess.STDOUT, cwd=S + "/run7")
def adb(*a): return subprocess.run(ADB + list(a), capture_output=True, text=True).stdout
caso = sys.argv[1]
if caso == "demonio":
    assert conectado(), "el móvil debe empezar conectado"
    caida = float(sys.argv[2]) if len(sys.argv) > 2 else 1.5
    for p in daemon_pids(): subprocess.run(["kill", p])
    time.sleep(caida); arrancar_demonio()
    # el reloj empieza cuando el servicio ya acepta conexiones (si tarda en arrancar, no es culpa del móvil)
    while subprocess.run(CTL + ["info"], capture_output=True).returncode != 0: time.sleep(0.1)
    if os.environ.get("REANUNCIAR"): reanunciar()
    t0 = time.time()
    r = esperar()
    print("PC caído %g s → móvil de vuelta a los %s" % (caida, "%.1f s de volver el servicio" % r if r is not None else "(NO volvió en 180 s)"))
elif caso == "wifi":
    assert conectado(), "el móvil debe empezar conectado"
    n0 = logins()
    adb("shell", "svc", "wifi", "disable"); time.sleep(5); t0 = time.time()
    adb("shell", "svc", "wifi", "enable"); r = esperar_nuevo(n0)
    print("wifi apagada 5 s y encendida → NUEVA conexión registrada a los %s" % ("%.1f s de encender la wifi" % r if r is not None else "(NO volvió en 180 s)"))
elif caso == "pantalla":
    assert conectado()
    # Con la pantalla apagada un buen rato: ¿sigue conectado y cuánto tarda en volver tras un corte?
    print("conectado:", conectado())
