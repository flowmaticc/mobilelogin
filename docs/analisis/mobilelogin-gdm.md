# Análisis línea a línea: `packaging/mobilelogin-gdm`

Fecha: 2026-12-22. 262 líneas, guion `sh` que **corre como root y reescribe `/etc/pam.d/*`**
(`gdm-password`, `sudo`, `sudo-i`, `polkit-1`, `sshd`, `gdm-ovirtcred`). Un fallo aquí puede dejar
al usuario sin `sudo` o sin SSH. ✅ justificada · ⚠️ con reparo · ❌ hay que corregirla.

## Resultado

| Id | Gravedad | Líneas | Fallo | ¿Reproducido? |
| --- | --- | --- | --- | --- |
| G1 | Alta | 43–45, 64, 70 | Los ficheros se generan con `comando \| write FICHERO`. Si `awk` o `grep` fallan, `write` instala igualmente la salida vacía y el guion **termina con éxito**: `/etc/pam.d/sudo` queda de 0 bytes | Sí: con un `awk` que falla, `on sudo` dio «rc=0» y `sudo` y `sudo-i` quedaron vacíos (0 bytes frente a 330) |
| G2 | Alta | 44 | `install` no es atómico: borra el destino (`unlink`) y lo recrea con modo 0600. Mientras tanto el servicio PAM **no existe o está vacío** y PAM aplica `other` (denegar) | Sí: alternando `on`/`off` en bucle, 3 165 de 3 025 342 lecturas (0,1 %) vieron `sudo` ausente o vacío |
| G3 | Media | 40–45, 225 | `set -e` no actúa dentro de funciones llamadas con `\|\|` (línea 225). Un `cp -a` fallido (disco lleno, línea 59) no aborta y se sigue sin copia de seguridad | Lectura |
| G4 | Baja | 43–45 | `write` sustituye un enlace simbólico por un fichero normal; el fichero al que apuntaba queda sin tocar | Sí |
| G5 | Baja | 221–224 | `strict gdm` avisa pero devuelve 0 y luego imprime «gdm on», que parece que se aplicó | Sí |
| G6 | Baja | 70, 41 | `strip_lines` y `has` actúan sobre cualquier línea que contenga `pam_mobilelogin.so`, también comentarios o líneas del administrador | Lectura |
| G7 | Baja | 84, 113 | Tras `off`, quedan `*.orig-mobilelogin` en `/etc/pam.d` aunque el fichero ya es idéntico al original | Sí: 4 ficheros sobrantes |
| G8 | Baja | 44 | `mktemp` sin `trap`: si `install` falla, queda en `/tmp` una copia de la pila PAM | Lectura |

**G1, G2, G3 (parcial), G4 y G8 corregidos el 2026-12-22**, con `scripts/prueba-gdm-pam.sh` (fallan con el guion antiguo, pasan con el nuevo). `write` ahora escribe un temporal en el mismo directorio, rechaza contenido vacío y hace `rename`; los llamantes capturan la salida de `awk`/`grep` antes de escribir; las restauraciones también pasan por `write`. **G5, G6 y G7 corregidos** también (prueba en `scripts/prueba-gdm-pam.sh`).

**Correcciones propuestas:** G1/G2/G4/G8, generar a un fichero temporal en el
mismo directorio, comprobar que no está vacío y que `awk`/`grep` terminaron bien, y `mv` (rename
atómico) sobre `readlink -f` del destino, con `trap`; G3, comprobar cada paso con `|| return 1`;
G5, devolver error; G6, comparar con una marca exacta de línea; G7, borrar la copia al restaurar.
Estas correcciones también sirven al bloqueo B6 de publicación (los scripts no deben dejar ficheros
ajenos a medias).

## Cómo se probó

En la VM `mobilelogin-ubuntu2604` (Ubuntu 26.04), dentro de `unshare -m` con una **copia** de
`/etc/pam.d` montada encima, para no tocar el real. Se probó: `on all`, `strict all`, `off all` y
comparación con el original (es idéntico salvo los `.orig`); el fallo de `awk` (con un `awk`
falso en el `PATH`); la ventana de G2 con un lector en bucle; y un enlace simbólico.
No se ha probado dentro de GDM, bloqueo de pantalla, `sudo` ni `sshd` reales.

## Línea a línea

| Líneas | Qué hace | Por qué está / qué pasaría sin ello | Estado |
| --- | --- | --- | --- |
| 1–23 | Shebang, licencia y cabecera de uso | Documenta sitios y modos. Afirma «solo se inserta o quita UNA línea»: cierto salvo el cambio `include`→`substack` en modo estricto | ⚠️ |
| 24 | `set -eu` | Aborta ante errores y variables sin definir; no cubre funciones en `\|\|` ni tuberías (G1, G3) | ⚠️ |
| 25 | `GDM_LINE`: `optional … mode=notify timeout=60` | Aviso al móvil en paralelo con la contraseña; `optional` no puede bloquear el acceso | ✅ |
| 26–27 | `WAIT_LINE`: `[success=done default=ignore] … mode=wait` | Si el móvil aprueba, entra; si no, sigue la contraseña | ✅ |
| 28–29 | `STRICT_LINE`: `required … require` | Contraseña y móvil: sin aprobación se deniega | ✅ |
| 30–32 | Directorios de ficheros PAM de la distro | Ubuntu pone `polkit-1` en `/usr/lib/pam.d` (confirmado en la VM) | ✅ |
| 33 | Marca de ficheros creados por el guion | Permite saber qué borrar al desactivar | ✅ |
| 34 | Ruta de `gdm-ovirtcred` | Servicio que canjea el token | ✅ |
| 35–36 | Localiza `pam_mobilelogin.so` | `head -n1` toma la primera; sin él no se activa nada | ✅ |
| 37–38 | `ANCHOR`: la línea que trae la contraseña | Solo se modifica si hay exactamente una (línea 58) | ✅ |
| 40 | `need_root` | Cambiar PAM requiere root | ✅ |
| 41 | `has` | Detecta si el fichero ya lleva el módulo (G6) | ⚠️ |
| 43–45 | `write` | Instala el contenido recibido. **No atómico, no comprueba la entrada** (G1, G2, G4, G8) | ❌ |
| 47–65 | `add_line` | Coloca la línea antes o después de la contraseña, y guarda copia antes del primer cambio (líneas 58–59). La lógica de colocación es correcta (probada); falla por `write` y por G3 | ⚠️ |
| 62, 64 | `include`→`substack` en modo estricto | En pilas Red Hat el `sufficient pam_unix` de un `include` saltaría la línea del móvil; el `substack` lo evita. No probado en Fedora | ⚠️ |
| 67–77 | `strip_lines` y `norm` | Quita las líneas y vuelve al original si solo cambia `include`/`substack` o los espacios. Probado: ida y vuelta idénticas | ✅ |
| 79–85 | `del_line` | Restaura el original si el resultado es idéntico; deja la copia (G7) | ⚠️ |
| 89–97 | `vendor_of`, `marked`, `present`, `content_of` | Resuelven ficheros fuera de `/etc/pam.d`; `/etc` tiene prioridad | ✅ |
| 99–110 | `prepare`, `set_file` | Crea en `/etc/pam.d` una copia marcada de la del sistema. Regenera la copia en cada activación (recoge cambios de la distro) | ✅ |
| 111–114 | `unset_file` | Borra la copia marcada o quita la línea | ✅ |
| 115–118 | `mode_of` | Detecta off/on/strict por texto exacto | ✅ |
| 120–138 | `ovirt_write` | Genera `gdm-ovirtcred` con `mode=token`, `pam_nologin`, `user != root` y el resto de `gdm-password`. Con F3 corregido, un modo mal escrito ya no autentica. Sin probar en GDM | ⚠️ |
| 140–150 | `gdm_on`, `gdm_off` | No pisa un `gdm-ovirtcred` ajeno | ✅ |
| 152–162 | `sudo_*` y `sudo-i` | Hereda de `sudo` si `sudo-i` solo lo incluye (Fedora) | ✅ |
| 164–170 | `polkit_*`, `ssh_*` | Misma mecánica | ✅ |
| 171–178 | `ssh_note` | Avisa si `UsePAM` no está en `yes`. Con clave pública el móvil no interviene (documentado) | ✅ |
| 180–195 | `site_status`, `available` | Lista los sitios que existen | ✅ |
| 197–203 | `sites` | Valida el nombre del sitio (probado: `foo` → salida 2) | ✅ |
| 205–211 | `status`, `status-all` | Sin root | ✅ |
| 212–229 | `on/off/strict` | Un sitio fallido no impide los demás. `strict gdm` devuelve 0 (G5) | ⚠️ |
| 230–241 | `update` | Depende de `mobilelogin-update` (bloqueo B4 de publicación) | ⚠️ |
| 242–257 | `restart` | Reinicia los servicios y diagnostica el puerto 47200 | ✅ |
| 258–262 | Uso | Salida 2 ante un comando desconocido | ✅ |

## Sin comprobar

- Fedora/RHEL, Arch y openSUSE (solo se ha probado Ubuntu 26.04).
- Comportamiento real en GDM, bloqueo de pantalla, `sudo`, polkit y `sshd` con el móvil.
