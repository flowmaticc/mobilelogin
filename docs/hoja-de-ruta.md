# Hoja de ruta de MobileLogin

Ordenada el 2026-12-22. Criterio: primero lo ya analizado y pequeño (con prueba), después lo que
falta demostrar, luego lo nuevo, y al final lo que se pidió dejar para el último o es muy grande.
Cada punto indica su origen. Estado: ⬜ por hacer · 🔎 analizado, sin corregir.

## Orden único de lo pendiente (2026-12-23)

El orden de trabajo de **todo lo que falta**, de este documento y de [propuestas.md](propuestas.md),
está en el [apartado 11 de propuestas.md](propuestas.md#11-orden-de-trabajo-único-para-este-documento-y-la-hoja-de-ruta).
Dónde cae cada punto abierto de aquí:

| Punto | Bloque |
| --- | --- |
| 2.4 releases antiguas | 6 |
| 3.1 detección inmediata | 4 |
| 3.2 probar la app de escritorio instalada | 7 |
| 2.3 pruebas reales con móvil | 9 |
| 4.1–4.5 análisis línea a línea | 10 |
| 3.3 contraseña y móvil en el inicio de sesión | 11 |
| 5 y 6 Debian/Ubuntu y otras distribuciones | 12 |
| 7.1 endurecer la app Android, 7.2 red team externa | 14 |

## 0. Cerrar la sesión actual

| # | Tarea | Origen |
| --- | --- | --- |
| 0.1 | ✅ Subir la rama `claude/laughing-lovelace-axezx5` (6 commits locales) y abrir PR | esta sesión |
| 0.2 | ✅ Quitar `docs/traspaso.md` antes de fusionar (es una nota temporal) | traspaso |

## 1. Correcciones ya analizadas (cada una con su prueba de regresión)

- **1.1**: ✅ D2: comprobar el código de emparejamiento antes de la atestación y `curl`; subprocesos a `spawn_blocking` *(Gravedad: Media; Origen: `analisis/daemon.md`)*
- **1.2**: ✅ D3: carrera entre vencimiento de espera y token emitido *(Gravedad: Baja; Origen: ídem)*
- **1.3**: ✅ D4: exigir `userAuthType == FINGERPRINT` y `ORIGIN == GENERADA` en la atestación *(Gravedad: Baja; Origen: ídem)*
- **1.4**: ✅ G5–G7: `strict gdm` devuelve error, coincidencia exacta de líneas, borrar `.orig` al restaurar *(Gravedad: Baja; Origen: `analisis/mobilelogin-gdm.md`)*
- **1.5**: ✅ F4–F6: cabecera del módulo PAM, `explicit_bzero`, comparar rangos ASCII *(Gravedad: Baja; Origen: `analisis/pam_mobilelogin.md`)*
- **1.6**: ✅ D6, D7: no ocultar errores de `ALTER TABLE`; limitar capacidades del servicio *(Gravedad: Baja; Origen: `analisis/daemon.md`)*
- **1.7**: ✅ D5, D8: documentar (redes de confianza no frenan a quien clona la MAC; la clave TLS está en la base) *(Gravedad: Info; Origen: ídem)*
- **1.8**: ✅ Issue 17: «Archivos del programa» en `.rpm` (`rpm -V`, contar archivos borrados) *(Gravedad: Media; Origen: GitHub)*

## 2. Demostrar lo que falta (pruebas)

- **2.1**: ✅ 4 de 6 hechas (12, 17, 27, 68); faltan 48 y 54 (necesitan GNOME con D-Bus y un móvil): 6 pruebas dinámicas de `docs/red-team.md`: token en bloqueo de otro usuario (12), QR caducado (17), pérdida del móvil (27, 68), token solo a gnome-shell (48), actualización con trozos alterados (54) *(Origen: red team)*
- **2.2**: ✅ `scripts/prueba-pam.sh` para todos los sitios: aprobar, rechazar, contraseña buena y mala, sin móvil, sin respuesta, otro usuario, `off` deja los ficheros idénticos *(Origen: notas otras distros)*
- **2.3**: 🔧 Probar en GDM, bloqueo, `sudo`, polkit y `sshd` reales con móvil: la matriz de PAM con móvil simulado pasa en Ubuntu 26.04, Debian 13 y Fedora 44 (SELinux); con la app en emuladores de Android 10 y 16 pasan aprobar, rechazar, interrumpir y dos solicitudes. **Falta con un móvil real y un PC con escritorio:** [pruebas-reales.md](pruebas-reales.md) *(Origen: traspaso)*
- **2.4**: ✅ Notas de v0.2.5 a v0.1.0 en `CHANGELOG.md` (las releases de GitHub solo existen de v0.2.6 en adelante) *(Origen: notas)*

## 3. Mejoras de producto

- **3.1**: 🔧 (2026-12-24: medida en un A7 real y mejorada la reconexión, ver `medidas-reconexion-a7.md`; faltan datos móviles, VPN, suspensión del PC y cambio de IP) Detección inmediata del PC por el móvil: primero medir (Pixel 10 y A7) los 9 escenarios wifi/datos; después reintento con espera creciente, búsqueda al conectar a una wifi y última IP + mDNS en paralelo. **No empezado:** necesita medir con la APK nueva en los dos móviles reales (el emulador no reproduce wifi/datos) *(Origen: idea 5)*
- **3.2**: ✅ Implementada en `gui/mobilelogin-settings` (menú lateral, 7 páginas, tema Ubuntu, logo arriba a la izquierda). Falta probarla instalada, con el servicio y pkexec reales, y el interruptor de acciones desde el móvil (pide servicio). Rediseño de la app de escritorio: maqueta HTML con todos los menús → revisión → implementación (`gui/mobilelogin-settings`) *(Origen: idea 4)*
- **3.1c**: ✅ Acciones desde el móvil y dos móviles a la vez probados en el Pixel y el A7 con la 0.3.2 *(Origen: pruebas con móviles)*
- **3.1b**: ✅ App Android sin depender del reloj absoluto del PC, plazos monótonos en el demonio y aviso en el escritorio; falta probar la APK nueva en el móvil (ver `pruebas-deteccion-movil.md`) *(Origen: pruebas con el Pixel)*
- **3.3**: ✅ Decidido el 2026-12-24: «contraseña y móvil» también en el inicio de sesión y la consola, **opcional** y a elección del usuario (hecho; ver `modo-estricto.md`). Falta probarlo con un GDM real y un móvil *(Origen: idea 1)*

## 4. Análisis línea a línea del resto del proyecto

Requisito transversal para publicar. Hechos: `pam/`, `packaging/mobilelogin-gdm`, `crates/daemon`.

- **4.1**: `packaging/lib/*` (`post-install`, `pre-remove`), `mobilelogin-update`, `mobilelogin-firewall`, `mobilelogin-credentials`, `stage.sh` *(Por qué en este orden: corren como root al instalar)*
- **4.2**: `crates/ctl`, `crates/proto` *(Por qué en este orden: frontera con el demonio y PAM)*
- **4.3**: `gui/*` *(Por qué en este orden: interfaz que usa `pkexec`)*
- **4.4**: `android/` *(Por qué en este orden: último y más grande)*
- **4.5**: `crates/phone-sim`, scripts, CI *(Por qué en este orden: de pruebas)*

## 5. Publicación en Debian y Ubuntu (`publicacion-debian-ubuntu.md`)

Objetivo: Debian unstable y Ubuntu 27.10 (Ubuntu 27.04 deja de importar de Debian el 2027-02-25).
Depende de los puntos 1 y 4.

- **5.1**: B1
  - *Qué hacer:* Crear `debian/` con debhelper (paquete fuente)
- **5.2**: B6, B8
  - *Qué hacer:* Rediseñar `postinst`/`prerm`: no tocar ficheros PAM de otros paquetes; usar `dh_installsystemd`
- **5.3**: B4, B5, B7
  - *Qué hacer:* Quitar del paquete de la distro el actualizador, la APK y los cambios de cortafuegos
- **5.4**: B2, B3
  - *Qué hacer:* Compilar sin red con los crates de Debian (`rusqlite` 0.40, `qrcode` 0.14, `base64` 0.23)
- **5.5**: B9
  - *Qué hacer:* Excluir `gradle-wrapper.jar` del tarball (`Files-Excluded`)
- **5.6**: `lintian`
  - *Qué hacer:* binarios sin símbolos, copyright, changelog, páginas de manual, conffile de autostart
- **5.7**: Trámite
  - *Qué hacer:* ITP, mentors.debian.net, padrino (RFS), cola NEW; Ubuntu por sincronización

## 6. Otras distribuciones y servidores (`notas/siguientes-pasos-otras-distros.md`)

**Hecho el 2026-12-24 (sin escritorio, con `scripts/distros/probar-distro.sh`):** Debian 13, Ubuntu Server 26.04, Fedora 44 con SELinux y openSUSE Tumbleweed. Todo correcto.
Arch Linux (sin paquete) también pasa las pruebas de PAM.
Falta: todas las variantes con escritorio (GDM, KDE/Kubuntu).

VM por distribución (Debian 13, Fedora con SELinux, Arch, Ubuntu Server, Kubuntu); política SELinux y
AppArmor; repositorios firmados con GPG (APT y DNF); KDE y otros escritorios; móvil fuera de la red
local; ✅ responder mDNS propio sin avahi (hecho el 2026-12-24); sistemas sin systemd (baja prioridad).

**Cómo se prueba (decidido el 2026-12-23).** Cada distribución, en una VM, **con escritorio y sin escritorio**
(servidor): Debian 13, Ubuntu 26.04 (escritorio y Server), Fedora con SELinux, openSUSE, Arch y Kubuntu.
En cada una: instalar el `.deb` o `.rpm`, ejecutar `scripts/prueba-pam.sh`, `prueba-gdm-pam.sh` y
`prueba-red-team-dinamica.sh`, vincular un móvil simulado y, en modo gráfico, comprobar pantalla de inicio y bloqueo;
en modo servidor, `sudo` y `sshd`.

**Cuidado del disco** (el disco de las VM no debe saturarse):
- Una VM cada vez; discos `qcow2` finos y pequeños (10–15 GB).
- Comprobar `df -h` antes y después de cada prueba.
- **Después de cada prueba, borrar lo que ocupe mucho:** ISO descargadas, `target/` y caché de `cargo`, paquetes `.deb`/`.rpm` y APK descargados, instantáneas y la propia VM si ya no hace falta.
- Compilar en una carpeta temporal que se elimina al terminar, nunca en el disco del sistema.

## 7. Al final, por petición

- **7.1**: ✅ (ya hecho; revisado el 2026-12-24, ver `analisis/instalacion-y-resto.md`) Endurecer la app Android contra peticiones falsas: enlace `mobilelogin://pair` abierto por otras apps, `filterTouchesWhenObscured`, aviso con depuración USB activa
  - *Motivo de dejarlo último:* Evita perder el control del móvil de pruebas mientras se prueba lo demás
- **7.2**: ⬜ Auditoría red team externa e independiente (la actual es interna) *(Motivo de dejarlo último: Cuando lo anterior esté cerrado)*

Aceptado, no se hace: Play Protect pide confirmación en cada versión; no se publica en Play Store.
