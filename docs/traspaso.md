# Traspaso de sesión (2026-12-22)

Nota temporal para continuar en otro equipo. **Borrarla antes de fusionar la rama.**

## Lo pedido

1. Anotar los requisitos para publicar en los repositorios oficiales de Debian y Ubuntu.
2. Analizar cada línea de todo el proyecto y poder justificarla.
3. Empezar el análisis por `pam/pam_mobilelogin.c` y, en local con Ubuntu, hacer pruebas.

## Hecho

Rama `claude/laughing-lovelace-axezx5`, subida. Sin PR. **No se ha cambiado código**, solo documentación.

- `docs/publicacion-debian-ubuntu.md`: requisitos, bloqueos B1–B9, `lintian` e inventario de ficheros.
- `docs/analisis/pam_mobilelogin.md`: las 384 líneas justificadas y fallos F1–F6.

## Pendiente

- ~~Corregir F1, F2 y F3~~ hecho, con prueba. Decidir si se corrigen F4–F6 y G1–G8 (`docs/analisis/mobilelogin-gdm.md`; G1 y G2 son lo urgente).
- Análisis de `crates/daemon` hecho: `docs/analisis/daemon.md` (D1 reproducido: la auditoría se puede inundar). D1 corregido. Pendientes: F4–F6, G5–G7, D2–D8.
- Seguir el análisis por lo que corre con privilegios: `packaging/mobilelogin-gdm`,
  `packaging/lib/*` y `crates/daemon`.
- Probar en GDM, bloqueo, `sudo`, polkit y `sshd` reales (no se ha hecho).
- Plazos: Ubuntu 27.04 deja de importar de Debian el 2027-02-25 (fuente secundaria);
  objetivo razonable, Debian unstable y después Ubuntu 27.10.

## Cómo reproducir F1–F3

**Solo en una máquina virtual o contenedor desechable:** crea un servicio en `/etc/pam.d`.
Necesita `gcc libpam0g-dev pamtester strace python3`. Desde la raíz del repositorio, como root:

```bash
d=$(mktemp -d); gcc -O2 -fPIC -shared -o $d/pam_ml.so pam/pam_mobilelogin.c -lpam
cat > $d/mock.py <<'PY'
import socket,sys,os,time
mode,path=sys.argv[1],sys.argv[2]
s=socket.socket(socket.AF_UNIX); s.bind(path); s.listen(0 if mode=="hang" else 8)
if mode=="hang":
    c=socket.socket(socket.AF_UNIX); c.connect(path)   # llena la cola; nunca se acepta
    time.sleep(600)
while True:
    a,_=s.accept()
    if mode=="close": a.close(); continue
    a.recv(4096)
    a.sendall(b'{"event":"result","outcome":"approved"}\n'); a.close()
PY
svc(){ printf 'auth [success=done default=ignore] %s %s\nauth requisite pam_deny.so\n' $d/pam_ml.so "$1" > /etc/pam.d/mlt; }
for m in hang close approve; do python3 -I $d/mock.py $m $d/$m.sock & eval P_$m=$!; done; sleep 1

# F1: con el fallo, sigue colgado hasta que timeout lo corta (salida 124)
svc "socket=$d/hang.sock timeout=5"; timeout 40 pamtester mlt root authenticate; echo $?
# F2: con el fallo, muere por SIGPIPE (salida 141)
svc "socket=$d/close.sock"; strace -f -o $d/st.txt -e trace=connect,write --inject=connect:delay_exit=500000 pamtester mlt root authenticate; echo $?
# F3: con el fallo, autentica pese al modo mal escrito
svc "socket=$d/approve.sock mode=tokn"; pamtester mlt root authenticate; echo $?

kill $P_hang $P_close $P_approve; rm /etc/pam.d/mlt
```
