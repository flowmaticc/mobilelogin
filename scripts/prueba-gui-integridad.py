#!/usr/bin/env python3
"""Prueba de changed_files() de gui/mobilelogin-settings (issue 17): .deb y .rpm, sin GTK."""
import ast, pathlib, sys

src = pathlib.Path(__file__).resolve().parent.parent / "gui" / "mobilelogin-settings"
tree = ast.parse(src.read_text())
fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "changed_files")
ns = {}
exec(compile(ast.Module([fn], []), str(src), "exec"), ns)
changed_files = ns["changed_files"]

casos = [
    ("dpkg: intactos", "", []),
    ("dpkg: modificado", "??5??????   /usr/sbin/mobilelogind\n", ["/usr/sbin/mobilelogind"]),
    ("dpkg: borrado", "missing      /usr/lib/x86_64-linux-gnu/security/pam_mobilelogin.so\n",
     ["/usr/lib/x86_64-linux-gnu/security/pam_mobilelogin.so"]),
    ("rpm: modificado", "S.5....T.    /usr/sbin/mobilelogind\n", ["/usr/sbin/mobilelogind"]),
    ("rpm: borrado", "missing     /usr/sbin/mobilelogin-ctl\n", ["/usr/sbin/mobilelogin-ctl"]),
    ("rpm: fichero de configuración con suma distinta", "S.5....T.  c /etc/mobilelogin.conf\n", ["/etc/mobilelogin.conf"]),
    ("rpm: solo permisos o fecha (sin suma)", ".M.....T.    /usr/sbin/mobilelogind\n", []),
    ("rpm: mezcla", "..5......    /a\nmissing     /b\n.......T.    /c\n", ["/a", "/b"]),
]
malos = 0
for nombre, salida, esperado in casos:
    obtenido = changed_files(salida)
    ok = obtenido == esperado
    malos += not ok
    print(("OK   " if ok else "FALLA ") + nombre + ("" if ok else f" (obtenido {obtenido})"))
sys.exit(1 if malos else 0)
