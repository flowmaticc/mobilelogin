#!/usr/bin/env python3
"""Ayuda para manejar el emulador: ui.py texts | tap TEXTO | has TEXTO | wait TEXTO [seg]"""
import re, subprocess, sys, time, os
A = os.environ.get("ML_ANDROID_DIR", "/mnt/wd-red-1tb/MobileLogin-Android")
ADB = [A + "/sdk/platform-tools/adb", "-s", os.environ.get("ML_SERIAL", "emulator-5554")]   # ML_SERIAL: otro móvil (p. ej. por USB)
def dump():
    subprocess.run(ADB + ["shell", "uiautomator", "dump", "/sdcard/u.xml"], capture_output=True)
    return subprocess.run(ADB + ["shell", "cat", "/sdcard/u.xml"], capture_output=True, text=True).stdout
def nodes(x):
    out = []
    for m in re.finditer(r"<node([^>]*)>", x):
        a = m.group(1)
        t = re.search(r' text="([^"]*)"', a); d = re.search(r'content-desc="([^"]*)"', a); b = re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', a)
        if not b: continue
        txt = ((t.group(1) if t else "") + " " + (d.group(1) if d else "")).strip()
        out.append((txt, (int(b.group(1)) + int(b.group(3))) // 2, (int(b.group(2)) + int(b.group(4))) // 2, 'clickable="true"' in a))
    return out
def find(want, x=None):
    want = want.lower()
    ns = nodes(x or dump())
    for txt, cx, cy, clk in ns:  # primero un botón; si no, cualquier texto
        if clk and want in txt.lower(): return cx, cy
    for txt, cx, cy, clk in ns:
        if want in txt.lower(): return cx, cy
cmd = sys.argv[1]
if cmd == "texts":
    for txt, *_ , clk in nodes(dump()):
        if txt: print(("[botón] " if clk else "") + txt[:110].replace("&#10;", " "))
elif cmd == "tap":
    p = find(sys.argv[2])
    if not p: print("no encuentro:", sys.argv[2]); sys.exit(1)
    subprocess.run(ADB + ["shell", "input", "tap", str(p[0]), str(p[1])]); print("toque", sys.argv[2])
elif cmd == "has":
    sys.exit(0 if find(sys.argv[2]) else 1)
elif cmd == "wait":
    end = time.time() + float(sys.argv[3] if len(sys.argv) > 3 else 20)
    while time.time() < end:
        if find(sys.argv[2]): print("ok:", sys.argv[2]); sys.exit(0)
        time.sleep(1)
    print("no apareció:", sys.argv[2]); sys.exit(1)
