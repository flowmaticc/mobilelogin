# Análisis: `crates/daemon` (mobilelogind)

Fecha: 2026-12-22. `main.rs` 1388 líneas, `attest.rs` 906, `db.rs` 410. El servicio corre como
**root**, escucha en TCP 47200 (TLS 1.3, móviles) y en `/run/mobilelogin/*.sock` (PAM y
`mobilelogin-ctl`). ✅ justificado · ⚠️ con reparo · ❌ hay que corregir.

## Resultado

- **D1**: Alta *(Dónde: `main.rs` 535–561, 526–531; `db.rs` 387–401)*
  - *Fallo:* Cualquier cliente TLS sin autenticar escribe una fila de auditoría (`login_failed`, `pair_failed`) por intento, sin límite. `prune` solo corre cada 6 h y, al correr, conserva únicamente las 50 000 últimas filas: **un atacante puede borrar el rastro legítimo en minutos** y llenar el disco entre dos limpiezas
  - *¿Reproducido?:* Sí: 16 hilos Python, 10 s → 3 409 intentos = 3 409 filas (≈340/s; 50 000 filas en ~2,5 min; en 6 h, unos 7 millones)
- **D2**: Media *(Dónde: `main.rs` 193–194, 215–221, 721–728, 733–748; ¿Reproducido?: No (lectura))*
  - *Fallo:* Llamadas bloqueantes (`curl` hasta 5 s, `id`, `loginctl`) dentro de tareas asíncronas, y **el código de emparejamiento se comprueba después** de la atestación y de `curl` (línea 194). Una app oficial con un QR falso (secreto inventado) llega hasta `curl` y bloquea un hilo del ejecutor; con muchas conexiones (hasta 128) se frena también el socket de PAM
- **D3**: Baja *(Dónde: `main.rs` 350–358, 922–940; ¿Reproducido?: No (lectura; ventana de milisegundos))*
  - *Fallo:* Carrera entre el vencimiento de una espera (`sudo`, modo `wait`) y la aprobación del móvil: si `authenticate` ya retiró su `waiter`, `handle_decision` emite un **token** como si fuera un inicio de sesión sin bloqueo, y se lo entrega al ayudante de GNOME
- **D4**: Baja *(Dónde: `attest.rs` 329–330, 198–205; ¿Reproducido?: No (endurecimiento))*
  - *Fallo:* La atestación exige `userAuthType & FINGERPRINT != 0`: aceptaría una clave que admite también PIN (valor 3). La app oficial pide solo biometría fuerte (`Keys.kt:79`), pero el servidor debería exigir `== FINGERPRINT`. Tampoco se comprueba el origen de la clave (`ORIGIN` = generada, no importada)
- **D5**: Baja *(Dónde: `main.rs` 1083–1093, 981–984; ¿Reproducido?: No (lectura))*
  - *Fallo:* «Redes de confianza» se decide por la MAC del router: es pública en la red local, así que un punto de acceso que la clone la cumple. Sirve para reducir la exposición en redes ajenas, **no es una defensa frente a un atacante en la misma red** (conviene decirlo en la documentación)
- **D6**: Baja *(Dónde: `db.rs` 78; ¿Reproducido?: Lectura)*
  - *Fallo:* `let _ = ALTER TABLE …` oculta cualquier error, no solo «la columna ya existe»
- **D7**: Baja *(Dónde: `mobilelogind.service`; ¿Reproducido?: Lectura)*
  - *Fallo:* Corre como root sin `CapabilityBoundingSet`; necesita muy pocas capacidades (llama a `loginctl` y `systemctl`)
- **D8**: Info *(Dónde: `db.rs` 458–460; ¿Reproducido?: Lectura)*
  - *Fallo:* La clave privada TLS se guarda en claro en SQLite (0600, `UMask=0077`). Una copia de seguridad de la base la filtra

**D1 corregido el 2026-12-22:** los fallos sin autenticar (`login_failed`, `pair_failed`) se anotan como mucho 20 por minuto y el resto se resume en una fila `failed_attempts_omitted`. Prueba: 22 pruebas unitarias; la misma inundación (3 417 intentos en 10 s) deja 20 filas en vez de 3 417. **D2, D3, D4, D6 y D7 corregidos** el mismo día (D5 y D8 documentados en `docs/auditoria.md`): el código de emparejamiento se comprueba antes de la atestación y de `curl`, y los subprocesos van en `block_in_place`; `handle_decision` y `authenticate` se serializan con el bloqueo de la base (sin token por error: no hay prueba determinista de la carrera, solo revisión y que pasan las pruebas); la atestación exige origen «generada» (las cadenas reales de la carpeta de pruebas lo cumplen) y rechaza claves que admiten PIN; `ALTER TABLE` solo ignora «ya existe»; la unidad de systemd corre con `CapabilityBoundingSet=` vacío (demonio probado con `CapEff=0`: `info`, `pair`, `devices`, `networks`; las acciones reales sobre una sesión gráfica no se probaron).

**Correcciones propuestas:** D1, limitar por origen y por minuto el registro de
fallos no autenticados, contar en vez de insertar, y recortar la auditoría en cada inserción;
D2, comprobar primero el código de emparejamiento (consulta sin consumirlo) y mover los
subprocesos a `spawn_blocking`; D3, que `authenticate` marque la solicitud como «con espera»
en la base de datos para que no emita token; D4, exigir `== FINGERPRINT` y `ORIGIN == 0`;
D5, documentar; D7, reducir capacidades.

## Cómo se probó

En la VM: `cargo test -p mobilelogind` (21 pruebas, todas pasan, incluidas cadenas de atestación
reales de móviles y 1000 mutaciones aleatorias sin pánico). Para D1, el demonio compilado se
ejecutó como usuario normal con una base temporal en 127.0.0.1:47299 y se le lanzaron
conexiones TLS con un `login` falso. No se ha probado con un móvil real en esta sesión, ni
D2 y D3 (requieren un móvil con atestación o un cliente que la imite).

## Línea a línea (por bloques)

### `main.rs`

- **1–31**: Licencia, documentación, importaciones *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Explica las dos interfaces (TLS y socket Unix)
- **32–64**: Argumentos de línea de órdenes *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `--allow-unattested` y `--simulate-actions` son solo para pruebas; el servicio no los pasa
- **66–96**: `Phone` y `State` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Estado compartido bajo `Mutex`; orden de bloqueo db → phones → waiters (línea 98), respetado en todo el fichero
- **100–112**: `lock_ok` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Sobrevive a un mutex envenenado: evita que un pánico deje el servicio sordo sin que systemd lo reinicie
- **114–132**: `send_json`, `recv_json` *(Por qué está / qué pasaría sin ello: Líneas JSON con tope de 64 KiB (`MAX_LINE`); Estado: ✅)*
- **134–148**: `user_exists` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Valida el nombre y consulta NSS; el módulo PAM aplica la misma regla
- **154–200**: `pair_device` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Versión, nombre, dos claves distintas, pruebas de posesión de ambas, atestación y un solo uso del código. Orden mejorable (D2)
- **202–246**: `check_revocation` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Consulta la lista de Google con `curl` (HTTPS, 5 s, 10 MB); sin Internet usa la lista guardada hasta 7 días. No interviene en el inicio de sesión
- **248–276**: `load_apk`, `send_update` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Comprueba el SHA-256 de la APK y la envía en trozos de 32 KiB. Es el bloqueo B4/B5 de publicación
- **278–285**: `login` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Dispositivo conocido y no revocado, y firma sobre el `nonce` del servidor. Los intentos fallidos se auditan sin límite (D1)
- **287–361**: `handle_decision` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* El mensaje firmado se reconstruye desde la base, nunca desde el móvil; solicitud pendiente, vigente y del mismo usuario; aprobar exige la clave con huella; rechazar vale con cualquiera. `decide` es atómico
- **363–381**: `issue_token` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Token de 32 bytes, solo se guarda su SHA-256, 30 s de vida
- **383–424**: `notify` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* No repite el aviso si hay uno de hace menos de 20 s
- **426–433**: `redeem` *(Por qué está / qué pasaría sin ello: Token de un solo uso y consume la aprobación; Estado: ✅)*
- **435–448**: `cancel` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Cancela pendientes del usuario y avisa a sus móviles
- **450–476**: `load_or_create_tls` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Certificado ECDSA P-256 autofirmado, una vez; solo TLS 1.3 y ALPN fijo. La clave queda en SQLite (D8)
- **478–670**: `handle_phone` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Saludo con `nonce`, 90 s para el primer mensaje, solo `Pair` o `Login` antes de iniciar sesión. Cierra al revocar
- **676–712**: `advertised_addr`, `pair_start` *(Por qué está / qué pasaría sin ello: IP para el QR; el UDP `connect` no envía nada; Estado: ✅)*
- **714–751**: `user_of`, `is_admin`, `user_sessions` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Consultan `id` y `loginctl` con argumentos separados y `--`, sin shell. Bloqueantes (D2)
- **753–816**: `action_request`, `action_confirm` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Reto de un solo uso ligado al móvil (60 s, 4 por móvil), se retira antes de verificar y exige la clave con huella
- **818–864**: `action_done`, `run_action`, `revoke` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Ejecuta con argumentos fijos tras verificar la firma; el apagado espera 2 s
- **866–943**: `authenticate` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Crea la solicitud, avisa y espera; 3–120 s. Sin móvil conectado responde `no_device` al instante. Carrera D3
- **945–984**: `user_name`, `current_network`, `network_allowed` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Lee `/proc/net/route` y `/proc/net/arp` (sin netlink, porque el aislamiento del servicio no lo permite). Ver D5
- **986–1078**: Cupos del socket de control y `log_limited` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Root tiene un cupo propio; ningún uid sin privilegios agota el de PAM; el registro se limita a 30 mensajes por minuto
- **1080–1204**: `handle_ctl` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* El uid lo da el kernel (SO_PEERCRED). Root: todo; otros usuarios: ver y quitar solo SUS móviles y su actividad. Un uid sin nombre queda como usuario vacío y no tiene móviles
- **1206–1352**: `main` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Socket 0666 en un directorio 0755 (root) o 0600/0700 (pruebas); límites de conexión; TLS con plazo de 15 s; limpieza cada 6 h; sale con SIGINT (la unidad usa `KillSignal=SIGINT`)
- **1354–1388**: Pruebas de cupos *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Comprueban el reparto y la liberación de plazas

### `db.rs`

- **1–59**: Esquema *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Claves públicas y hashes; nunca contraseñas. `nonce` único
- **61–80**: `open` *(Por qué está / qué pasaría sin ello: Crea la carpeta y deja el fichero en 0600; Estado: ✅)*
- **82–105**: `host_id`, `meta_*` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Identificador estable del equipo y almacén clave/valor
- **107–156**: `audit`, `list_audit*` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Todas las consultas están parametrizadas; no hay SQL construido con datos del usuario
- **158–186**: `insert_pairing`, `take_pairing` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Un solo uso con `UPDATE … WHERE used_at IS NULL`
- **188–255**: Dispositivos *(Por qué está / qué pasaría sin ello: Alta, consulta, revocación idempotente; Estado: ✅)*
- **257–355**: Solicitudes *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Transiciones atómicas `pending → approved/denied/expired/cancelled`
- **357–385**: Tokens *(Por qué está / qué pasaría sin ello: Canje de un solo uso; Estado: ✅)*
- **387–401**: `prune` *(Por qué está / qué pasaría sin ello: Recorta datos antiguos; no protege contra D1; Estado: ⚠️)*
- **403–410**: `consume` *(Por qué está / qué pasaría sin ello: `approved → consumed`, atómica; Estado: ✅)*

### `attest.rs`

- **1–55**: Documentación y tipos *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Siete comprobaciones; las raíces de Google van incluidas en el binario
- **57–136**: DER mínimo y estricto *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Rechaza formas no canónicas, longitudes indefinidas y desbordamientos; la prueba de mutaciones no provoca pánicos
- **138–205**: `AuthList` y constantes *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Cada etiqueta, una sola vez; sin campos ambiguos
- **207–257**: `verify` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Firmas de la cadena, raíz de Google, la clave atestada es la registrada
- **259–301**: `check_path` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Reglas de CA y de longitud de ruta; sin extensiones críticas desconocidas. **Las fechas no se exigen, a propósito** (raíces de 2016 caducadas el 24/05/2026 con móviles en uso); documentado
- **303–357**: `check_key_description` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Reto igual al `nonce`, hardware, firma EC P-256, biometría en cada uso, bootloader bloqueado, arranque verificado, app oficial. Ver D4
- **359–389**: `chain_serials`, `revoked` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Números de serie sin ceros a la izquierda, como la lista de Google
- **391–406**: `expected_signers` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Falla cerrado: sin huella oficial no se vincula salvo en pruebas
- **408–455**: `check_app_id` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Analiza la estructura, un solo paquete exacto y firma oficial; no busca bytes sueltos
- **457–480**: `summary`, `verify_pairing` *(Por qué está / qué pasaría sin ello: Ambas cadenas son obligatorias; Estado: ✅)*
- **482–906**: Pruebas *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* 21 en total con el resto; incluyen cadenas reales de Pixel, Samsung y Sony

## Sin comprobar

- Cómo se comporta el demonio con muchos móviles reales y con `UsePAM` en SSH.
- El archivo `attestation-roots/google-pqc-ca1.pem` no se carga en `ROOTS` (solo hay dos raíces); hay
  cadenas de prueba `tokay_*_MLDSA` en `tests-data`. Hay que aclarar si los móviles nuevos con
  atestación postcuántica se vinculan o se rechazan.
