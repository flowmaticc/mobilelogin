# Análisis línea a línea: instalación, ayudantes y resto (bloque 10)

Revisión interna del 2026-12-24, hecha leyendo el código. No sustituye a una auditoría externa.
Gravedad: Media / Baja / Info. ✅ = corregido y probado.

## Alcance honesto

- **4.1 Instalación y ayudantes**: `packaging/lib/post-install`, `pre-remove`, `debian/*`, `mobilelogin-firewall`, `mobilelogin-credentials`, `mobilelogin-update` (entero), `mobilelogin-mdns`, `stage.sh`, las unidades de systemd *(Estado: Completo)*
- **4.2 `ctl` y `proto`**: `crates/ctl/src/main.rs` (casi todo) y de `crates/proto/src/lib.rs` las utilidades, claves y firmas (`verify`, `sign`), los mensajes firmados (`AuthChallenge`, `ActionChallenge`, `pair_message`, `conn_message`), los sockets y los mensajes de red; `attest.rs` en lo que tocaron los cambios (campo del parche y revocación) *(Estado: Casi completo)*
- **4.3 `gui/*`**: Todas las llamadas a programas (`run`, `pkexec`, `subprocess`), todo el texto con formato y lo que se cambió en este trabajo; no se ha releído línea a línea el dibujo de las páginas *(Estado: Casi completo)*
- **4.4 `android/`**: El manifiesto, `Security.kt`, `Updater.kt`, `Keys.kt`, el certificado fijado de `Link.kt` y los ficheros que se cambiaron (`LinkService`, `Hub`, `ApprovalActivity`, `Notifications`, `Biometric`, `MainActivity`, `Store`, `WizardActivity`, `ScanActivity`); no `Discovery.kt` ni `HostActivity.kt` a fondo *(Estado: Casi completo)*
- **4.5 `phone-sim`, scripts, CI**: `.github/workflows/ci.yml` y `release.yml` (permisos, secretos, acciones); de `phone-sim` y los scripts, solo lo que se ejecutó *(Estado: Parcial)*

## 4.1 Instalación y ayudantes

- **I1**: Media
  - *Hallazgo:* `pre-remove` llama a `mobilelogin-gdm off all` con `|| true`. Si falla (fichero PAM con forma inesperada, error de escritura), queda una línea `required pam_mobilelogin.so` en `sudo`, `polkit` o `sshd` y dpkg **borra el módulo**: esos servicios dejan de funcionar
  - *Estado:* ✅ `pre-remove` quita las líneas que queden y avisa; `scripts/prueba-preremove.sh` (VM) lo comprueba con un `mobilelogin-gdm` roto y conserva los comentarios del administrador
- **I2**: Baja *(Estado: ✅ nombre exacto: `gdm` o `Debian-gdm`)*
  - *Hallazgo:* `mobilelogin-credentials` entregaba el token a cualquier `gnome-shell` de un usuario cuyo nombre **empezara** por «gdm»
- **I3**: Info *(Estado: ✅ se rechazan `""`, `/`, `.`, `..`)*
  - *Hallazgo:* `stage.sh` hace `rm -rf "$R"` con `R` de la línea de órdenes (script de compilación) sin comprobar que no sea `/` o `.`
- **I4**: Baja
  - *Hallazgo:* El actualizador llamaba a `curl` sin fijar el protocolo: una redirección a `http://` se habría seguido
  - *Estado:* ✅ `--proto '=https' --proto-redir '=https'` en las 4 llamadas; la firma Ed25519 ya impedía instalar nada manipulado
- **I5**: Info
  - *Hallazgo:* `post-install` reinicia `mobilelogind` con `|| true`: si la versión nueva no arranca, el paquete queda «instalado» y roto
  - *Estado:* El actualizador automático ya lo detecta y vuelve atrás (bloque 5). Una instalación manual con `apt` no lo hace
- **I6**: Info
  - *Hallazgo:* `mobilelogin-firewall on` no hace nada si ufw no está activo; si el usuario lo activa después, el puerto 47200 queda cerrado hasta volver a ejecutarlo
  - *Estado:* La app de escritorio debería avisar (pendiente)
- **I7**: Info *(Estado: Correcto: es una purga)*
  - *Hallazgo:* `postrm purge` borra `/var/lib/mobilelogin` entero, incluida la copia `update/last-good` del actualizador

**Qué está bien:** el ayudante de credenciales solo emite la señal a procesos concretos (nunca en difusión), y la política
de D-Bus deja el nombre solo a root; `mobilelogin-update` comprueba la firma antes de leer el `SHA256SUMS`, el nombre y la
versión del paquete antes de instalarlo, y ahora vuelve atrás si el servicio no arranca; el cortafuegos solo borra reglas
que llevan su comentario o texto exacto.

## 4.2 `mobilelogin-ctl` y `mobilelogin-proto`

- **C1**: Info *(Estado: Aceptado)*
  - *Hallazgo:* `--socket RUTA` permite que `pkexec mobilelogin-ctl` (root) se conecte a un socket elegido por quien lo invoca. Solo envía las peticiones del protocolo y no entrega secretos
- **C2**: Baja
  - *Hallazgo:* Si no hay socket del sistema y `XDG_RUNTIME_DIR` no está definido, `client_socket` usa `/tmp/mobilelogin-UID/…`, una ruta predecible en un directorio compartido
  - *Estado:* ✅ `client_socket` no usa la carpeta si ya existe y es de otro usuario
- **C3**: Info *(Estado: Solo root o un administrador con `pkexec`)*
  - *Hallazgo:* `ctl test --service` acepta texto libre; el móvil lo enseña como etiqueta

**Qué está bien:** la codificación de lo que firma el móvil lleva una etiqueta de dominio por tipo de mensaje y campos con longitud
(`put`), así que dos mensajes distintos no pueden dar los mismos bytes; `MAX_LINE` limita cada línea; los mensajes nuevos de esta
versión (`origin`, `Report`, `Notice`) llevan valores por defecto y no cambian lo que se firma; el origen se limpia (`clean_origin`).

- **P1**: Info *(Estado: Correcto; documentado)*
  - *Hallazgo:* Lo que firma el móvil lleva una etiqueta de dominio distinta por tipo (`AUTH`, `CONN`, `PAIR`, `ACTION`) y todos los campos con su longitud: no hay confusión entre mensajes. `AuthChallenge` incluye el equipo, el usuario, el servicio, el `nonce` y los plazos; **no** incluye el origen (IP), que se envía aparte solo para mostrarlo
- **P2**: Info *(Estado: Aceptado)*
  - *Hallazgo:* Las firmas ECDSA P-256 son maleables (`s` o `n-s`), pero cada solicitud solo se decide una vez, así que no sirve para nada
- **P3**: Info *(Estado: Aceptado)*
  - *Hallazgo:* `display_code` toma 4 bytes del hash módulo 10^6: sesgo mínimo y no es un secreto (solo ayuda a comparar con el PC)
- **P4**: Info *(Estado: Correcto)*
  - *Hallazgo:* `ActionChallenge` incluye el dispositivo, así que un reto firmado por un móvil no sirve para otro

## 4.3 `gui/*`

- Todas las órdenes con `pkexec` llevan argumentos fijos o sacados de listas cerradas (modos, sitios) o de la lista de
  móviles que da el propio servicio; el nombre de usuario sale de `pwd`.
- Los nombres de móvil se escapan con `markup_escape_text` donde se usan con formato; los diálogos nuevos
  («¿Es tu móvil?», «Quitar») lo hacen.
- La franja de actualización (U5) usa el texto de `project.json`, que solo escribe root.
- Las órdenes con `pkexec` son todas de la lista cerrada de la interfaz. El nombre de la wifi (`nmcli`) va como un argumento aparte a `trust-network --label` (sin shell) y se escapa al mostrarlo. El reinicio usa `sh -c 'exec "$0"'` con la ruta como parámetro, sin interpretarla.
- Pendiente: relectura línea a línea del dibujo de las páginas.

## 4.4 `android/`

- El manifiesto de la versión publicada solo exporta `MainActivity` (icono) y `BootReceiver` (que comprueba la acción);
  `DenyReceiver`, `InstallReceiver`, el servicio y las demás pantallas no están exportados. El enlace `mobilelogin://pair`
  existe solo en el manifiesto de **depuración** y `handleIntent` lo ignora en la app publicada. `allowBackup=false` y sin
  tráfico sin cifrar.
- Las pantallas que deciden algo ignoran los toques cuando otra ventana las cubre (`filterTouchesWhenObscured`), y la app avisa
  si la depuración USB está activa. Esto cubre lo que la hoja de ruta tenía como punto 7.1 (revisado el 2026-12-24).
- Probado en emuladores con huella virtual: aprobar, rechazar, interrumpir, «No he sido yo» y dos solicitudes (ver
  [pruebas-reales.md](../pruebas-reales.md)).

- **K1**: Info *(Estado: Aceptado; documentado)*
  - *Hallazgo:* `Updater.chunk` comprueba el SHA-256 de la APK, pero ese valor lo anuncia el mismo PC que envía el fichero: solo detecta corrupción. La defensa real es que Android **solo instala una APK firmada con la misma clave** que la app instalada, y que el PC solo vincula móviles con la firma oficial (`apk.json`)
- **K2**: Info *(Estado: Correcto)*
  - *Hallazgo:* Los trozos se aceptan solo en orden, sin repetir ni pasar del tamaño anunciado (máximo 200 MB) y el último completa el tamaño exacto
- **K3**: Info *(Estado: Correcto; el aviso al usuario está en la app)*
  - *Hallazgo:* La clave de aprobar (`Keys.gen`) exige huella en cada firma (`setUserAuthenticationRequired`, `BIOMETRIC_STRONG`, parámetros con duración 0) y se invalida si se añade una huella nueva (`setInvalidatedByBiometricEnrollment`): hay que volver a vincular. En Android 10 usa la API antigua (validez -1: por operación)
- **K4**: Info *(Estado: Correcto)*
  - *Hallazgo:* `Link.PinnedTrust` acepta solo el certificado cuya huella SHA-256 venía en el QR (sin comprobar nombre ni emisor, a propósito) y rechaza clientes
- **W1**: Baja *(Hallazgo: El CI no ejecutaba `prueba-actualizador.sh`)*
  - *Estado:* ✅ añadido (`sudo scripts/prueba-actualizador.sh`)

**Qué está bien (CI):** todas las acciones fijadas por SHA (y un trabajo que lo comprueba), `cargo audit`, `clippy -D warnings`,
permisos de solo lectura salvo el trabajo que publica, y los secretos de firma solo en el trabajo de Android.

## 4.5 `phone-sim`, scripts y CI

Sin revisar. Los scripts de prueba se han ejecutado, pero no se han leído buscando fallos.
