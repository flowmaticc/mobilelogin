# Propuestas e ideas (sesión del 2026-12-22)

Documento único de análisis y propuestas. **Casi nada de esto está implementado: lo hecho se marca con ✅
(R1, R2, R7, U1, U2 y U3 el 2026-12-23, y el bloque 2).** Los hallazgos salen de leer el código salvo que se diga que se probaron.

## Índice

1. [Principio: decide el usuario](#1-principio-decide-el-usuario)
2. [Auditoría de seguridad](#2-auditoría-del-código-actual)
3. [Root protegido: endurecimiento](#3-fase-1-endurecimiento)
4. [Root protegido: diagnóstico de solo lectura](#4-fase-1-diagnóstico-de-solo-lectura)
5. [Root protegido: fases siguientes](#5-fases-siguientes)
6. [Cifrado y otras vías de conexión](#6-otras-vías-de-conexión)
7. [Experiencia de usuario y fallos](#7-experiencia-de-usuario-y-fallos)
8. [Versiones y actualizaciones](#8-versiones-y-actualizaciones)
9. [Otros dispositivos (solo idea)](#9-otros-dispositivos-solo-idea)
10. [Demo del rediseño del móvil](#10-demo-del-rediseño-del-móvil)
11. [Orden de trabajo](#11-orden-de-trabajo-único-para-este-documento-y-la-hoja-de-ruta)

## 1. Principio: decide el usuario

- Todo es **opcional** y está desactivado por defecto.
- Cada protección se activa **por separado**. Quien quiera proteger algo decide qué.
- El usuario puede activarla **aunque arriesgue quedarse sin acceso** si pierde el móvil. El
  programa avisa de lo que puede pasar y de cómo se recupera, y pide confirmarlo, pero no lo
  impide ni exige un segundo móvil.
- Cada cambio dice cómo se deshace.

**Límite que ninguna opción quita:** la huella protege la entrada a root. Quien ya es root en el
equipo encendido puede quitar el requisito, leer la memoria o sustituir el programa, y cifrar la
instalación no lo impide.

## 2. Auditoría del código actual

Revisión interna hecha leyendo el código de la versión 0.3.3, centrada en lo que afecta a este
modo. No sustituye a una auditoría externa.

- **Leído**: módulo PAM, `mobilelogin-gdm`, casi todo el demonio y la base de datos, `mobilelogin-ctl`, `packaging/`, `install.sh`, app de escritorio y app Android
- **No revisado**: `attest.rs`, casi todo `crates/proto`, CI, simulador y scripts de prueba
- **Ejecutado**: `cargo test --workspace`: 30 tests, todos correctos

### Hallazgos

- **R1 ✅**: Alta, depende de la configuración *(Comprobado: Sí, con servicios PAM de prueba)*
  - *Hallazgo:* El modo estricto se puede saltar en Debian/Ubuntu si hay un `sufficient` en `common-auth`
- **R2 ✅**: Alta *(Comprobado: Por lectura)*
  - *Hallazgo:* Modo estricto en `sudo` sin polkit: se desactiva desde las ventanas de administrador solo con la contraseña
- **R3**: Media *(Comprobado: Por lectura)*
  - *Hallazgo:* Tras autorizar una vez, polkit no vuelve a preguntar durante unos minutos
- **R4**: Media *(Comprobado: Por lectura)*
  - *Hallazgo:* Un proceso del usuario puede quitar sus móviles sin contraseña y dejarle sin `sudo`
- **R5 ✅**: Media *(Comprobado: Por lectura)*
  - *Hallazgo:* El móvil recibe usuario, equipo, servicio y código. Con `sudo` no ve la orden. **Decisión (2026-12-23):** PAM no da la orden de forma fiable en la fase de autenticación, así que no se enseña. Sí se comprueba siempre el código: va en el título de la huella (`Aprobar acceso · CÓDIGO`), en la pantalla y en la notificación, junto con el servicio y, si lo hay, el origen
- **R6**: Información *(Comprobado: Por lectura)*
  - *Hallazgo:* Las actualizaciones automáticas instalan como root lo que firme la clave del proyecto, sin huella
- **R7 ✅**: Baja *(Comprobado: Por lectura)*
  - *Hallazgo:* Nombres de usuario con `@` o `$` (dominios) no podían usar el móvil. Corregido, hasta 64 caracteres; `\` sigue sin admitirse

**R1.** `add_line` (`packaging/mobilelogin-gdm`) pone la línea obligatoria después de la de la
contraseña. Si es `auth include X` la convierte en `substack`, pero `@include common-auth` se
deja igual. Con un `@include`, un `sufficient` (o `success=done`) de dentro termina la pila con
éxito y la línea del móvil no se ejecuta. Pasa lo mismo con un `sufficient` anterior en el
propio fichero, en cualquier distribución. La configuración por defecto de Ubuntu usa saltos
(`success=N`) y no está afectada; lo estaría un equipo con, por ejemplo,
`auth sufficient pam_u2f.so`. `status-all` seguiría diciendo `strict`.
*Corrección propuesta:* antes de activar, rechazar la pila si hay un `sufficient` o
`success=done` que pueda saltarse la línea; o sustituir el `@include` por un `substack`.

**R2.** La app permite activar cada sitio por separado. Con `strict` solo en `sudo`,
`pkexec mobilelogin-gdm off sudo` pasa por polkit, que pide solo la contraseña.
[modo-estricto.md](modo-estricto.md) lo menciona; el diálogo de la app, no.
*Corrección propuesta:* avisar al activar un sitio sin el otro, y permitirlo si el usuario quiere.

**R3.** `org.mobilelogin.policy` usa `auth_admin_keep`: la app conserva la autorización unos
minutos para desactivar sitios o añadir un móvil. `sudo` también recuerda la contraseña.
*Corrección propuesta:* opción para usar `auth_admin` y `timestamp_timeout=0`.

**R4.** El socket de control deja que cada usuario quite sus propios móviles (`Revoke` en
`crates/daemon/src/main.rs`). No da acceso a nada, pero con el modo estricto es una denegación
de servicio. *Corrección propuesta:* opción para exigir administrador al quitar un móvil.

**R5.** El móvil recibe usuario, equipo, servicio y código. Con `sudo` no ve la orden. Un
proceso que lance `sudo` justo cuando se espera una solicitud solo se distingue por el código.
*Corrección propuesta:* comprobar siempre el código; estudiar si PAM puede informar la orden de
forma fiable.

**R6.** La firma Ed25519 se comprueba bien, pero quien tenga la clave privada puede instalar
código como root. Se desactiva con `AUTO_UPDATE=no` en `/etc/mobilelogin/update.conf`.

**R7.** `valid_name` (`pam/pam_mobilelogin.c`) solo admite letras, cifras, `.`, `_` y `-`. En
modo estricto esos usuarios quedan sin acceso.

### Qué está bien

- El módulo PAM falla cerrando en modo estricto y ante un `mode=` desconocido, y comprueba que
  quien atiende el socket es root.
- Aprobar exige la firma con la clave biométrica; el mensaje se reconstruye desde la base del PC.
- Pedir accesos, vincular móviles y canjear tokens es solo para root.
- La clave del móvil no sale del hardware y exige huella en cada firma.
- El actualizador y el instalador no instalan nada sin firma y suma correctas.

## 3. Fase 1: endurecimiento

Cada punto es independiente. **Antes de empezar:** deja abierta una terminal de root hasta
comprobar que todo funciona, y ten probada una forma de recuperar el equipo.

### 3.1 Contraseña y huella para root

```bash
sudo mobilelogin-gdm strict sudo
sudo mobilelogin-gdm strict polkit     # sin esto, ver R2
```

Con `on` en lugar de `strict`, **el móvil solo basta** para ser root, sin contraseña. Comprueba
también R1 con el diagnóstico. Deshacer: `sudo mobilelogin-gdm on sudo` (u `off`).


### 3.2 Cerrar las vías que esquivan la huella

- **`su` y la consola como root**: `sudo passwd -l root` *(Cómo deshacerlo: `sudo passwd -u root`)*
  - *Riesgo:* Puede dejar inservible el modo de recuperación (ver 3.5)
- **`sudo` recordado**: `sudo visudo -f /etc/sudoers.d/zz-estricto` con `Defaults timestamp_timeout=0` *(Cómo deshacerlo: Borrar ese fichero; Riesgo: Una huella por cada orden)*
- **Reglas sin contraseña**: Quitar `NOPASSWD` y `!authenticate` con `visudo` *(Cómo deshacerlo: Volver a ponerlas; Riesgo: Fallan las tareas automáticas que las usen)*
- **SSH como root**: `PermitRootLogin no` en `/etc/ssh/sshd_config.d/00-estricto.conf` y reiniciar SSH *(Cómo deshacerlo: Borrar ese fichero; Riesgo: Sin acceso remoto como root)*
- **Grupos equivalentes a root**: `sudo gpasswd -d USUARIO docker` (igual con `lxd`, `disk`) *(Cómo deshacerlo: `sudo gpasswd -a USUARIO docker`; Riesgo: El usuario necesitará `sudo` para usarlos)*

Las claves SSH de un administrador abren su sesión sin móvil, pero para ser root necesita `sudo`.
Los programas SUID y los fallos del sistema también pueden dar root: mantén el equipo al día.

### 3.3 Robo del portátil o acceso físico

- **Disco cifrado (LUKS)**: Al instalar el sistema; añadirlo después exige copia de seguridad *(Riesgo: Sin la clave se pierden los datos)*
- **Secure Boot**: En la BIOS/UEFI *(Riesgo: Algunos controladores dejan de cargar)*
- **Contraseña de GRUB**: `grub-mkpasswd-pbkdf2` y la documentación de tu distribución *(Riesgo: Mal puesta, la pide en cada arranque)*
- **Contraseña de BIOS y sin arranque USB**: En la BIOS/UEFI *(Riesgo: Si se olvida, puede requerir servicio técnico)*

El móvil no interviene en el arranque: estas medidas son contraseñas, no huella.

### 3.4 Otras amenazas

- **Intruso que intenta ser root:** 3.1 y 3.2, comprobar el código y rechazar lo inesperado.
- **Intruso que ya es root:** no se puede impedir. Reinstalar. Arranque medido, *lockdown* y
  sistema firmado (dm-verity, IMA) lo dificultan, dependen de la distribución y quedan fuera.
- **Otra persona que usa el equipo:** no darle `sudo` completo, solo órdenes concretas que no
  permitan abrir una terminal ni escribir ficheros como root.
- **Copias de seguridad:** `/var/lib/mobilelogin/db.sqlite` contiene la clave TLS; cifrarlas.

### 3.5 Recuperación

El modo de recuperación descrito en [modo-estricto.md](modo-estricto.md) necesita una consola de
root. Con la contraseña de root bloqueada, algunas distribuciones la niegan. **No está probado
en ninguna.** Antes de bloquear root, arranca en recuperación y comprueba que entras; la
alternativa es un USB de rescate, que exige la clave del disco y poder arrancar desde USB.

## 4. Fase 1: diagnóstico de solo lectura

Estas órdenes no cambian nada. `sudo` es para leer ficheros protegidos.

```bash
# MobileLogin: sitios y móviles
mobilelogin-gdm status-all
mobilelogin-ctl devices

# R1: líneas que pueden saltarse la del móvil (idealmente, sin resultados)
sudo grep -HnE '^[^#]*(sufficient|success=done)' \
  /etc/pam.d/sudo /etc/pam.d/sudo-i /etc/pam.d/polkit-1 /etc/pam.d/common-auth /etc/pam.d/sshd 2>/dev/null \
  | grep -v pam_mobilelogin

# Contraseña de root (L = bloqueada)
sudo passwd -S root

# sudo sin contraseña y tiempo que se recuerda
sudo grep -rnE '^[^#]*(NOPASSWD|!authenticate|timestamp_timeout)' /etc/sudoers /etc/sudoers.d

# Reglas polkit que autorizan sin preguntar (algunas del sistema son normales)
sudo grep -rn 'polkit.Result.YES' /etc/polkit-1/rules.d /usr/share/polkit-1/rules.d

# SSH
sudo sshd -T | grep -Ei '^(permitrootlogin|passwordauthentication|kbdinteractiveauthentication|usepam) '

# Grupos equivalentes a root
getent group docker lxd incus-admin disk

# Disco, Secure Boot y GRUB
lsblk -o NAME,TYPE,FSTYPE,MOUNTPOINTS
mokutil --sb-state
sudo grep -E '^[[:blank:]]*(set superusers|password)' /boot/grub/grub.cfg /boot/grub2/grub.cfg 2>/dev/null

# Actualizaciones automáticas (sin resultado = activadas)
grep -s AUTO_UPDATE /etc/mobilelogin/update.conf
```

Las rutas y órdenes varían según la distribución y no se han probado en un equipo con
MobileLogin instalado. En R1, un resultado no prueba por sí solo que se pueda saltar: depende de
si la línea está antes de la del móvil.

## 5. Fases siguientes

Sin implementar.

### Fase 2: activar y deshacer desde la app

1. Primero corregir R1 y avisar de R2.
2. Una pantalla «Root protegido» con el diagnóstico y **un interruptor por protección** (3.1 y
   3.2, además de las opciones de R3, R4 y R6).
3. Antes de cada activación: qué se gana, qué se puede perder, cómo se recupera y confirmar. Si
   hay un solo móvil o la recuperación no está probada, se advierte y **se permite igualmente**.
4. Guardar la configuración anterior y restaurarla al desactivar.
5. GRUB, BIOS, LUKS y Secure Boot solo se explican: la app no los toca.

Opciones nuevas a estudiar, también a elección:

- **Contraseña y huella también al iniciar sesión y en la consola de texto**: Sin móvil no se entra de ninguna forma normal; solo desde el arranque
- **Modo estricto solo para ciertos usuarios (hoy es para todo el equipo)**: Los demás quedan sin esa protección
- **Contraseña y huella también con SSH por clave pública**: Fallan las conexiones automáticas

### Fase 3: el móvil comprueba el PC

Con el TPM, el PC enviaría al móvil una prueba firmada de cómo ha arrancado, y el móvil avisaría
si ha cambiado. **Detecta, no impide**; lo que root cambie después del arranque no se ve salvo
que además se mida con IMA. Las actualizaciones de kernel cambian las medidas y pueden dar falsas
alarmas. Necesita un prototipo aparte.

## 6. Otras vías de conexión

Sin implementar.

### Cómo va hoy

PC y móvil hablan siempre por **TLS 1.3**; el móvil solo acepta el certificado cuya huella venía
en el QR (`Link.kt`), y aprobar exige además una firma con huella. Van sin cifrar el anuncio mDNS
(nombre del equipo, identificador y parte de la huella, que no dan acceso). Quien esté en la red
puede ver que hay conexión, entre qué direcciones y cuándo, no su contenido. El móvil usa Wi-Fi
o Ethernet, nunca datos móviles.

### Vías estudiadas

- **Wi-Fi o cable en la red local**: La actual
- **Bluetooth**: **Viable, la siguiente a estudiar.** El mismo TLS y las mismas firmas por encima; no se confía en el cifrado del emparejamiento Bluetooth
- **VPN propia (WireGuard) para usarlo fuera de casa**: Viable sin abrir puertos a Internet; hay que probar cómo elige red la app
- **Cable USB entre móvil y PC**: Posible, con trabajo aparte (compartir red por USB o modo accesorio). Sin depuración USB: con `adb`, nunca
- **Puerto abierto en el router o servidor intermediario**: Descartado: expone el PC o hace depender de un tercero
- **NFC, Wi-Fi Direct**: Descartados: pocos PC tienen NFC y Wi-Fi Direct es complejo sin aportar mucho

Bluetooth añade superficie de ataque (la pila Bluetooth de los dos equipos) y obliga a dar
permisos nuevos al móvil (`BLUETOOTH_CONNECT`) y al servicio (`AF_BLUETOOTH`, política SELinux).
La cercanía no demuestra presencia: la señal se puede retransmitir. Las redes de confianza no
se aplican a Bluetooth. Por eso, desactivado por defecto.

### Aprobar cada vía

Cada vía se activa por separado y reutiliza las claves del móvil ya vinculado.

| Paso | Dónde | Qué se pide |
| --- | --- | --- |
| 1 | PC | Contraseña de administrador, sin recordarla (`auth_admin`) |
| 2 | Móvil | Huella, que firma un reto «activar Bluetooth en este PC» |
| 3 | PC | El servicio comprueba la firma y solo entonces escucha por esa vía |

Desactivar una vía pide solo la contraseña en el PC.

Cambios respecto a «clave y huella en los dos»:

- **Huella en el PC:** muchos equipos no tienen lector. Se usa la contraseña en el PC y la huella
  en el móvil; el lector del PC, si lo hay, puede sustituir o acompañar a la contraseña según la
  configuración de PAM.
- **PIN y huella en el móvil:** la huella la impone el hardware. El PIN además solo lo puede
  comprobar la app, sin la misma garantía. Se puede ofrecer como opción, sabiendo eso.

Como en todo este documento, quien ya es root en el PC puede activar una vía sin aprobación.

## 7. Experiencia de usuario y fallos

No reproducidos en un PC ni en un móvil. U5 lo observó el usuario.

### Riesgo de quedarse fuera

- **U1 ✅**: La app dice que, si pierdes el móvil, entres por la consola y elijas «Solo contraseña». Con `sudo` y polkit en modo estricto no se puede: ambos piden el móvil. Solo queda el modo de recuperación, como dice bien `modo-estricto.md`
  - *Propuesta:* Corregir la nota de «Dónde se usa» y el diálogo de activación
- **U2 ✅**: Se puede activar «Contraseña y móvil» sin ningún móvil vinculado o conectado, desde la app o la terminal
  - *Propuesta:* Avisar de que se perderá el acceso ya, y pedir confirmación
- **U3 ✅**: Al quitar el último móvil, la app dice «Podrás volver a añadirlo cuando quieras». En modo estricto, añadir uno exige el móvil *(Propuesta: Aviso específico en ese caso)*
- **U4 ✅**: En modo estricto, si el móvil no está conectado en ese instante (tarda hasta 60 s en reconectar en segundo plano), se deniega sin esperar
  - *Propuesta:* Esperar un tiempo a que conecte **Corregido en el código (2026-12-23):** en «contraseña y móvil» el PC espera hasta 12 s (`--connect-grace`) a que reconecte un móvil vinculado; probado en la VM.

### Seguridad

- **S1 ✅**: Alta *(Propuesta: Probado con `prueba-fase1.sh` (PC))*
  - *Qué pasa:* SSH en «Móvil o contraseña»: la línea del móvil va antes de la contraseña, así que quien intente entrar por SSH con tu usuario hace sonar tu móvil **sin saber la contraseña**, y si apruebas, entra. **Corregido a medias:** la solicitud muestra la IP de origen (`PAM_RHOST` → demonio → móvil) y el script y la app avisan al elegir ese modo en SSH. No se prohíbe el modo, solo se avisa y se recomienda «Contraseña y móvil»
- **S2 ✅**: Media
  - *Qué pasa:* Quien fotografíe el QR de vinculación antes que tú (5 minutos) puede vincular su móvil a tu usuario. **Variante hecha:** al vincular, la app de escritorio pregunta «¿Es tu móvil?» (con «No lo reconozco: quitarlo») y el PC avisa a los demás móviles del usuario. No se añadió el código de 6 cifras en el móvil: el QR es de un solo uso, así que si otro lo usa primero, tu móvil recibe el error de «QR ya usado»
  - *Propuesta:* Por lectura; la app de escritorio sin probar con la interfaz
- **S3 ✅**: Información
  - *Qué pasa:* Las solicitudes repetidas pueden llevar a aprobar por cansancio. **Hecho:** botón «No he sido yo» (pantalla y notificación; se anota en el PC como `request_reported` y sale en «Actividad») y límite de 10 solicitudes por minuto y usuario (`--rate-limit`; pasado el límite se pide la contraseña sin molestar al móvil)
  - *Propuesta:* Probado con `prueba-fase1.sh`; la parte Kotlin sin compilar

S1 requiere que SSH admita contraseña o `keyboard-interactive`.

### Fallos probables en el móvil

- **A1 ✅**: Con la app a la vista, una segunda solicitud mientras se muestra otra no aparece: la pantalla no atiende el nuevo aviso y no hay notificación
  - *Dónde:* `ApprovalActivity`, `LinkService.onRequest` **Corregido en el código (2026-12-23):** con una pantalla de aprobación abierta, la nueva solicitud va a la notificación.
- **A2 ✅**: Si la pantalla de aprobación se gira o se recrea, no vuelve a pedir la huella y no hay forma de aprobar
  - *Dónde:* `ApprovalActivity` (`asked`) **Corregido en el código (2026-12-23):** la huella se vuelve a pedir al recrear la pantalla y hay un botón «Usar la huella».
- **A3 🔧**: Cualquier interrupción de la huella (tiempo, bloqueo por intentos, salir) se enviaba como **rechazo**. **Visto en el uso real el 2026-12-23:** 4 solicitudes de `gdm-password` seguidas con `request_denied` del A7 («la notificación se cierra muy rápido»). Corregido en el código (`onInterrupted`: solo el botón «Rechazar» rechaza; si se interrumpe, la solicitud sigue pendiente y la notificación se repone sin abrir la pantalla sola). Falta compilarlo en la CI y probarlo en el móvil *(Dónde: `ApprovalActivity.ask`, `Biometric.kt`)*
- **A4 ✅**: Anota «Aprobado» antes de que el PC lo confirme; si el envío falla, no se avisa
  - *Dónde:* `Hub.reply`, `Link.send` **Corregido en el código (2026-12-23):** la nota dice «enviada»; «aceptada» solo la anota la respuesta del PC.
- **A5 ✅**: Sin permiso de cámara, sugiere abrir el QR con la cámara del sistema, que la app no admite y la app del PC desaconseja
  - *Dónde:* `ScanActivity` **Corregido en el código (2026-12-23):** sin permiso de cámara se ofrece abrir los ajustes de la app, no la cámara del sistema.
- **A6 ✅**: Al vincular no se fuerza la Wi-Fi como en la conexión normal: en una Wi-Fi sin Internet puede salir por datos y fallar
  - *Dónde:* `MainActivity.pair` **Corregido en el código (2026-12-23):** la vinculación usa la misma Wi-Fi que el servicio (`Hub.lan`).
- **A7 ✅**: Si se deniega dos veces un permiso, el botón del asistente deja de hacer nada
  - *Dónde:* `WizardActivity` **Corregido en el código (2026-12-23):** si se denegó y Android no vuelve a preguntar, el botón abre los ajustes de la app.
- **A8 ✅**: Cualquier rechazo al conectar detiene los reintentos hasta reiniciar el servicio de la app
  - *Dónde:* `LinkService.Worker` **Corregido en el código (2026-12-23):** solo un rechazo «revocado» o «desconocido» detiene los reintentos; el resto se reintenta con espera.

### Fallos vistos en el uso real (2026-12-23)

- **V1**: `mobilelogin-mdns` se reiniciaba cada 5 s desde la 0.3.1 (465 veces en este PC): `DynamicUser=yes` hace que el bus del sistema de Ubuntu 26.04 cierre la conexión. Sin anuncio mDNS el móvil no encuentra el PC por nombre, y cada fallo dejaba una traza que puede disparar el aviso de «error del sistema». Reproducido en la VM
  - *Estado:* ✅ corregido en el código (`User=nobody`, mensaje claro sin traza); falta publicarlo
- **V2**: Las 4 solicitudes de `gdm-password` rechazadas «por el móvil» sin que el usuario tocara nada, y el diálogo de polkit con «Acceso rechazado en el móvil» (informes de problemas del sistema)
  - *Estado:* Es A3: corregido en el código; falta CI y prueba en el móvil

### Mejoras de uso

**Escritorio**

- Las listas se borran y se vuelven a crear cada 3 y 10 segundos: puede haber parpadeo y pérdida
  del foco o de la posición. Actualizar solo lo que cambia.
- «Todo en orden» solo mira el servicio. Debería contar también móviles y modo estricto.
- El historial dice «se pidió la contraseña» también cuando el modo estricto denegó el acceso.
- Falta un botón «Probar ahora» que envíe una solicitud de prueba antes de activar un sitio.
- Tema oscuro forzado y textos solo en español: seguir el tema del sistema y traducir.

**Móvil**

- Tras vincular dice «bloquea la pantalla del PC», pero ese sitio hay que activarlo antes en el
  PC.
- La solicitud debería mostrar un resultado claro: enviado, aceptado o fallido.
- Explicar qué hacer cuando no conecta (misma Wi-Fi, VPN, servicio del PC) con un botón
  «Reintentar».
- Con varios PC, resaltar de cuál es la solicitud.

### U5. Tras actualizar, la app de escritorio sigue mostrando la versión anterior

Observado por el usuario: si la versión nueva cambia la interfaz, hay que cerrar la app y
volver a abrirla. La causa se ve en el código:

- `gui/mobilelogin-settings` se carga una vez; actualizar el paquete cambia el archivo, no el
  programa que ya está en marcha. `post-install` reinicia los servicios, no la app.
- Es de instancia única (`do_activate`): abrirla otra vez desde el menú enseña la ventana vieja.
- La versión mostrada (`PROJECT`) también se lee solo al arrancar.
- `gui/mobilelogin-badge`, que arranca con la sesión, sigue con el código viejo hasta cerrar
  sesión.

**Propuesta**

1. La app vigila `/usr/share/mobilelogin/project.json`. Si cambia la versión, muestra una franja
   «MobileLogin se ha actualizado» con el botón **Reiniciar**, que la cierra y la vuelve a abrir
   en la misma página.
2. No reiniciar sola mientras haya un diálogo abierto (por ejemplo, el QR de vinculación).
3. Lo mismo al terminar «Buscar ahora», y también con las actualizaciones automáticas.
4. El indicador del dock se reinicia solo al detectar el cambio.

Hay que comprobarlo con `.deb` y `.rpm`, actualizando con la app abierta.

### A9. El punto gris sobre el icono de la app está siempre

Pedido por el usuario el 2026-12-23 (captura: el punto de notificación sobre el icono, en la
carpeta del launcher). Debería salir **solo cuando haya un PC conectado, y en verde**.

**Qué se sabe (2026-12-24, comprobado con `dumpsys notification`):**
- En el Samsung A7 (app 0.3.3) solo hay una notificación activa (la permanente de «conexión») y su canal tiene el punto
  desactivado. **No hay solicitudes huérfanas**: el diagnóstico del 2026-12-23 era un error, porque esas líneas eran del historial
  de notificaciones del sistema.
- **En el Pixel 10 (Android 17, app 0.3.3) la causa está confirmada:** la única notificación activa es la permanente
  (`ONGOING_EVENT|NO_CLEAR|FOREGROUND_SERVICE`, canal `conexion`) y ese canal tiene **`mShowBadge=true`** (y
  `importancia=2`, no la mínima). Se creó en una versión anterior sin `setShowBadge(false)`, y Android **no cambia los
  ajustes de un canal ya creado**: por eso el punto está siempre en el Pixel y no en el A7 (que instaló después).

**Hecho en el código (compilado y probado en el emulador de Android 10 con una instalación nueva: los canales `espera`, `conexion-ok` y `avisos-app` salen sin punto, la permanente usa `conexion-ok` en verde con el PC conectado y pasan las 21 comprobaciones de `scripts/emulador/pruebas-app.sh`; **sin probar la actualización sobre el canal viejo del Pixel**, porque la APK de depuración no se instala sobre la publicada):**
1. Los avisos de la app (actualización lista, móvil nuevo) van a un canal nuevo `avisos-app` **sin punto**; el canal
   antiguo `actualizaciones` se borra (Android no deja cambiar su punto).
2. La notificación permanente usa el canal `conexion-ok` (importancia baja, color verde, sin punto) con un PC conectado,
   y el canal **nuevo `espera`** (mínima, gris, sin icono en la barra, sin punto) sin ninguno; el canal viejo `conexion`, que en el
   Pixel tenía el punto, se borra al arrancar el servicio.
3. Se cancelan los avisos de solicitud que ya no están pendientes (red de seguridad; no era la causa del punto).

**Límites de Android:** un servicio en primer plano tiene que mostrar una notificación mientras vive; el color
y la forma del punto los decide el launcher (en el Pixel sale del icono y no se puede forzar a verde). Con las
solicitudes pendientes de verdad sí es normal que haya punto.

### Avisos sobre el móvil (no bloquean)

Informan para que el usuario decida. Se muestran en el PC y en la app, se pueden descartar y no
cambian qué puede aprobar el móvil. Lo que hoy se rechaza al vincular se sigue rechazando.

- **Parche de seguridad antiguo (por ejemplo, más de 12 meses)**: Al vincular, en la atestación; después, lo dice la app *(Fiabilidad: Verificado solo al vincular)*
- **Atestación sin comprobar contra la lista de revocación (sin Internet)**: El PC ya lo anota; falta mostrarlo *(Fiabilidad: Alta)*
- **Certificado revocado **después** de vincular**: El PC repite la consulta de vez en cuando, cuando tiene Internet *(Fiabilidad: Alta)*
- **Se ha vinculado un móvil nuevo**: El PC avisa en el escritorio y a los otros móviles *(Fiabilidad: Alta)*
- **Móvil sin usar desde hace meses: ¿quitarlo?**: Última conexión, en el PC *(Fiabilidad: Alta)*
- **Varias solicitudes rechazadas o «No he sido yo» seguidas**: Registro del PC; sugiere cambiar la contraseña *(Fiabilidad: Alta)*
- **Las huellas del móvil han cambiado y hay que volver a vincular**: Android invalida la clave; la app lo explica *(Fiabilidad: Alta)*
- **Depuración USB activada**: Lo comprueba la app (ver 7.1 de la hoja de ruta) *(Fiabilidad: Orientativa)*

«Orientativa» y lo que «dice la app» puede falsearse en un móvil ya comprometido: un aviso ausente
no garantiza que el móvil sea seguro.

Primero propondría: móvil nuevo vinculado, parche antiguo y revocación posterior.

## 8. Versiones y actualizaciones

### Cómo va hoy

- **Versión de protocolo**: `1` (ALPN `mobilelogin/1`). Se comprueba al vincular y al leer el QR, no al conectar
- **App del móvil**: El PC le ofrece su APK si la del móvil es más antigua. No hay versión mínima
- **Mensajes desconocidos**: El móvil los ignora; el PC cierra la conexión
- **PC**: Busca en GitHub a los 5 min de arrancar (más hasta 15 min al azar) y cada 6 h. Instala solo si la firma es válida
- **Límite**: La APK llega por la conexión ya iniciada: si se rompe, el móvil no puede actualizarse desde el PC

Android no permite bajar de versión sin desinstalar, y desinstalar borra las claves. Un fallo de
la app se corrige publicando una versión nueva. Al instalar, Android cierra la app y esta vuelve
a conectar (`MY_PACKAGE_REPLACED`): no hace falta un botón de reinicio. La primera vez pide
permiso y confirmación.

### Reglas para no dejar a nadie sin acceso

1. **La contraseña y la recuperación no dependen de MobileLogin**, salvo que el usuario elija lo
   contrario sabiendo el riesgo.
2. **Canal mínimo que no cambia:** conectar, identificarse y actualizar funcionan igual en todas
   las versiones.
3. **Compatibilidad en los dos sentidos:** PC y móvil hablan el protocolo actual y el anterior
   (N y N-1). Así da igual cuál se actualice primero.
4. **Un mensaje desconocido se ignora o se responde con error**, sin cerrar la conexión.
5. **El número de versión de la app no bloquea nada.** Solo un protocolo ya no admitido o un
   fallo de seguridad grave.
6. **Nunca se bloquea actualizar**, aunque se bloquee aprobar.
7. **Con modo estricto activo no se retira compatibilidad sin avisar**, dar un plazo y dejar que
   el administrador decida.

| Estado | Cuándo | Qué ocurre |
| --- | --- | --- |
| Al día o compatible | Mismo protocolo, o anterior admitido | Todo funciona |
| Actualización disponible | Hay una más nueva | Aviso |
| Actualización necesaria | Protocolo retirado o fallo grave | No aprueba, pero sí puede actualizarse |

La versión mínima la declara el paquete firmado, no un servidor.

### El móvil se actualiza desde GitHub (alternativa al PC)

Para cuando el PC no se la puede dar o estás fuera de casa.

- **Orden:** primero el PC (red local, sin Internet); GitHub solo si el PC no responde o no trae
  una versión más nueva.
- **Solo al pulsar «Actualizar».** La app hoy no usa datos móviles para hablar con el PC: antes de
  descargar con datos debe decirlo y mostrar el tamaño.
- **Comprobaciones:** HTTPS a la publicación de este proyecto, firma de `SHA256SUMS` con la clave
  pública incluida en la app, suma de la APK y código de versión mayor. Android además exige la
  misma firma que la app instalada.
- **Ed25519:** la app admite Android 10; hace falta comprobar que puede verificar esa firma en
  versiones antiguas o incluir una biblioteca.
- **Enlace de reserva** visible para descargarla con el navegador si la app falla.
- La primera vez Android pide permitir la instalación, y Play Protect puede pedir confirmación.

### El PC se actualiza al encender

- Buscar poco después de arrancar, sin retrasar el arranque ni el inicio de sesión.
- Sin Internet, reintentar cuando vuelva la conexión, no solo a las 6 h.
- Antes de instalar, guardar el paquete actual. Después, comprobar que el servicio arranca y
  responde; si no, **volver al anterior** y avisar. Con el modo estricto esto es imprescindible:
  un servicio roto deja sin `sudo`.
- No reinstalar solo una versión que ya falló.
- Borrar los archivos de las releases antiguas quita la posibilidad de descargarlas: el paquete
  anterior tiene que quedar guardado en el propio PC.

### Móvil más nuevo que el PC, y PC sin Internet (solo red local)

- **Protocolo N y N-1**: El móvil nuevo habla el antiguo: todo funciona. Las funciones nuevas se ocultan
- **El móvil está dos o más protocolos por delante**: No se puede evitar con N-1. Antes de actualizar, la app debe mirar la versión de sus PC y avisar de que dejarán de funcionar
- **Actualizar el PC sin Internet**: Copiar el paquete firmado a mano (USB) e instalarlo
- **Idea opcional: el móvil le pasa el paquete al PC**: El PC verifica la firma y pide permiso de administrador. Añade superficie de ataque: estudiar aparte

Con varios PC, el móvil debe ser compatible con **todos** antes de actualizarse solo.

### Pruebas obligatorias antes de publicar

- Móvil anterior con PC nuevo, y móvil nuevo con PC anterior: conectar, aprobar y actualizar.
- Actualización del PC que falla a medias o deja el servicio sin arrancar.
- Modo estricto durante todas ellas, comprobando que la recuperación funciona.

Ninguna regla garantiza que no haya un fallo: la recuperación desde el arranque debe estar
probada antes de activar el modo estricto.

## 9. Otros dispositivos (solo idea)

No es una propuesta de trabajo.

- **Llave FIDO2**: La mejor alternativa; ya funciona en Linux con `pam_u2f`
  - *Pega:* No muestra qué apruebas. Su `sufficient` habitual salta el modo estricto (R1)
- **Tableta u otro Android**: Viable con huella y atestación *(Pega: Sin actualizaciones es peor opción)*
- **Tarjeta inteligente (PIV, DNIe)**: Viable con PIN *(Pega: Lector y configuración)*
- **iPhone o iPad**: Viable *(Pega: Otra app y otra verificación)*
- **Reloj**: Regular *(Pega: PIN y desbloqueado mientras se lleva)*
- **Lector del PC**: Cómodo, seguridad variable *(Pega: No es un segundo dispositivo)*
- **TOTP**: Respaldo sin red *(Pega: Secreto en el PC y vulnerable a engaños)*

SMS, correo o la simple cercanía (Bluetooth, NFC) no sirven como prueba.

## 10. Demo del rediseño del móvil

Maqueta con datos inventados: [maqueta/app-movil.html](maqueta/app-movil.html) (abrir en el navegador).
Sigue el estilo de la app de escritorio. Copia privada en línea:
https://claude.ai/artifact/BCH5ZKS6y1F1zBAGPoa81Z (pulsar **Play**).

- Secciones: Resumen, Mis PC, Actividad y Ajustes.
- **Por aprobar:** solicitudes que esperan respuesta antes de caducar.
- **Alias por PC**, guardado solo en el móvil: alias en grande y nombre real del equipo debajo,
  también en la solicitud y la actividad. El nombre real no se edita y no se admite un alias igual
  al nombre o alias de otro PC.
- Cancelar la huella no rechaza; «aceptado» solo cuando responde el PC; solicitudes en cola;
  «No he sido yo»; aviso al quitar un PC.
- Requieren cambios en PC o protocolo: origen de la solicitud, sitios de cada PC, código de
  vinculación confirmado en el PC, «Probar ahora» y registro de «No he sido yo».
- En Ajustes muestra la actualización por el PC y, si no responde, desde GitHub.

## 11. Orden de trabajo (único para este documento y la hoja de ruta)

Orden pensado por dependencias: lo que cambia el protocolo va después de la compatibilidad N/N-1;
lo que toca la misma pantalla o el mismo fichero va en el mismo bloque; lo que exige una
recuperación probada va después de las actualizaciones con vuelta atrás. Estado: ⬜ por hacer ·
🔧 en curso · ✅ hecho. Los números entre paréntesis (2.3, 3.1…) son los de
[hoja-de-ruta.md](hoja-de-ruta.md).

- **Bloque 1** ✅: **No dejar a nadie fuera, solo en el PC** (hecho el 2026-12-23, sin publicar aún; probado en la VM con `prueba-gdm-pam.sh` y `cargo test`): R1, R2, R7, U1, U2, U3
  - *Por qué en este lugar:* No cambia el protocolo ni la app del móvil; los cuatro tocan `mobilelogin-gdm` y los diálogos de la app de escritorio, así que se hacen juntos
- **Bloque 2** ✅: **Compatibilidad de protocolo N y N-1** (hecho el 2026-12-23; `cargo test` y `clippy` en la VM, la parte Kotlin la compila la CI y no está probada en un móvil): el PC ignora un mensaje desconocido sin cerrar la conexión (`FromPhone::Unknown`); rango de protocolo admitido `MIN_PROTOCOL_VERSION`..`PROTOCOL_VERSION` en el PC y la app; `min_app_version_code` en `apk.json` (paquete firmado, `MIN_APP_VERSION_CODE` en `stage.sh`): con una app más antigua el PC no deja aprobar pero sí actualizar, y marca la oferta con `required`. **Hecho después:** los estados «al día / disponible / necesaria» salen en la app de escritorio. **Queda:** mostrarlos en la app del móvil. El aviso «un PC suyo está dos protocolos atrás» no tiene sentido hasta que exista un protocolo 2
  - *Por qué en este lugar:* Hay que tenerla antes de añadir mensajes nuevos al protocolo
- **Bloque 3** ✅: **Datos de cada solicitud y de la vinculación** (2026-12-23): hechos R5, S1, S2 (variante), S3 y el aviso de móvil nuevo (probado el lado del PC en la VM con `prueba-fase1.sh`, `cargo test` y `clippy`; la parte Kotlin y la de la app de escritorio no están probadas con la interfaz). **Hechos después (2026-12-24):** aviso de **parche de seguridad antiguo** (se lee el campo `osPatchLevel` de la atestación al vincular, se guarda en el resumen del móvil y la app de escritorio avisa si tiene más de 12 meses) y de **revocación posterior** (el PC guarda las series de la atestación y las vuelve a mirar en la lista de Google a los 10 minutos de arrancar y cada 24 h; si alguna está revocada lo anota una vez como `attestation_revoked`; no quita el móvil solo); probados con tests y clippy. **Sin hacer:** descartar los avisos, el aviso de «móvil sin usar desde hace meses» y el de «varias solicitudes rechazadas seguidas»
  - *Por qué en este lugar:* Todos añaden campos a la solicitud o al emparejamiento; hacerlos por separado obligaría a subir el protocolo varias veces
- **Bloque 4** 🔧: **App Android: fallos y detección del PC** (2026-12-23): hechos en el código A1–A8, U4 y A9 (avisos huérfanos fuera y notificación verde con un PC conectado). U4 y el PC, probados en la VM con `prueba-fase1.sh` y `prueba-pam.sh`; **el Kotlin compila y se probó en emuladores de Android 10 y 16** (ver el bloque 9); falta probarlo en el Pixel y el A7. **Falta:** 3.1 (medir y mejorar la detección inmediata, necesita la APK nueva en el Pixel y el A7) y las mejoras de uso del móvil (resultado claro de la solicitud, «Reintentar», resaltar de qué PC es cada solicitud) **Actualización 2026-12-24 (3.1):** medida la reconexión en un Samsung A7 real y corregidos dos retrasos (búsqueda mDNS de 6 s en cada intento rechazado y esperas que se duplicaban demasiado pronto): de hasta 126 s a unos segundos en caídas cortas del PC; el límite que queda es el ahorro de energía de la wifi del móvil tras un rato largo en reposo (20–85 s). Detalle y límites en [medidas-reconexion-a7.md](medidas-reconexion-a7.md). Sin medir: datos móviles, VPN, suspensión del PC y cambio de IP
  - *Por qué en este lugar:* Todo cae en `LinkService`, `ApprovalActivity`, `Hub` y `MainActivity`; A8 y 3.1 son el mismo bucle de reintentos
- **Bloque 5** 🔧: **Actualizaciones** (2026-12-23): hecho en el PC y probado en la VM con `scripts/prueba-actualizador.sh` (órdenes de pega, 18 comprobaciones) y `prueba-firma.sh`: el actualizador guarda el paquete que funcionó (`/var/lib/mobilelogin/update/last-good`, también desde `install.sh`), comprueba que `mobilelogind` arranca y responde tras instalar, **vuelve a la versión anterior** si no, no reinstala una versión que ya falló, no actualiza solo con «contraseña y móvil» activado y sin copia previa, y con el PC sin Internet reintenta a los 10 minutos (salida 75) en vez de esperar 6 h; el temporizador busca 5 min tras arrancar (+5 de margen al azar). **U5 hecho en el código** (franja «se ha actualizado» con botón Reiniciar que conserva la página y no reinicia con un diálogo abierto; el indicador del dock se relanza solo), sin probar con la interfaz. **Móvil desde GitHub hecho (2026-12-24):** botón «Buscar actualización en GitHub» en Ajustes (`GithubUpdate.kt`): HTTPS, firma Ed25519 del `SHA256SUMS` con la clave del proyecto (librería `net.i2p.crypto:eddsa`, porque Android 10–12 no trae Ed25519; `scripts/comprobar-clave-app.sh` vigila en la CI que sea la misma clave que la del PC), suma de la APK, mismo paquete y versión mayor, tamaño y datos móviles avisados. Probado en el emulador de Android 10 contra la publicación real v0.3.3: con la clave buena llega hasta el instalador de Android, con una clave cambiada dice «La firma no es válida; no se instala». **Falta:** probar con un `.deb` real que la app abierta muestra la franja, y actualizar el paquete real con una versión mala
  - *Por qué en este lugar:* La vuelta atrás es imprescindible antes del modo estricto ampliado; U5 depende de que el PC sepa que cambió la versión
- **Bloque 6** ✅: **Limpieza de releases y ramas y notas antiguas** (hecho el 2026-12-23): notas de v0.2.5 a v0.1.0 en `CHANGELOG.md`; borrados los archivos de las releases v0.2.6 a v0.3.2 (las releases y la v0.3.3 se conservan) y las 14 ramas remotas, que estaban fusionadas en `main`. Queda solo `main`
  - *Por qué en este lugar:* Borrar los archivos de las releases antiguas solo es seguro cuando el paquete anterior queda guardado en el PC (bloque 5)
- **Bloque 7** ✅: **App de escritorio** (2026-12-23): listas de móviles y actividad sin parpadeo (solo se rehacen si cambian o cada minuto); «Todo en orden» mira también los móviles y el modo estricto («Falta vincular un móvil», «Ningún móvil conectado»); el historial dice «acceso denegado» (y no «se pidió la contraseña») en los sitios con «contraseña y móvil»; botón **Probar ahora** (solicitud de prueba por `pkexec mobilelogin-ctl test`). Arranca y corre 16 s sin errores de Python en Broadway con un bus de sesión privado. **Decidido no hacer:** seguir el tema del sistema (la decisión del 2026-12-22 es un solo tema Ubuntu oscuro) y traducir (la app es solo en español). **Queda para probar en un PC con escritorio:** `pkexec` y el servicio reales, (los estados «al día / disponible / necesaria» de la app de cada móvil ya salen en «Servicio y actualizaciones»: el PC guarda ahora el código de versión de cada móvil y calcula el estado, `app_status`; probado con un test; falta verlo en la interfaz con un móvil)
  - *Por qué en este lugar:* Aprovecha los avisos del bloque 3 y el estado de actualización del bloque 5
- **Bloque 8** ✅: **Rediseño de la app del móvil** (2026-12-24): cuatro secciones con barra inferior (Resumen con el estado de conexión y «Por aprobar», Mis PC con alias y «Reintentar», Actividad y Ajustes con la actualización desde GitHub, revisar permisos y la versión). Compila y pasa las 21 comprobaciones del emulador de Android 10 con las secciones nuevas. **Queda de la maqueta, sin hacer:** el estilo exacto de la app de escritorio (colores y tarjetas), el resultado «aceptada/fallida» en cada solicitud más allá del registro y el estado «al día / disponible / necesaria» dentro del móvil **Arreglo 2026-12-24:** en Android 10 el texto y las tarjetas tocaban el borde de la pantalla (faltaba el margen base); corregido y comprobado con capturas del emulador
  - *Por qué en este lugar:* Necesita los bloques 3, 4 y 5; el rediseño es lo último que se toca en la app
- **Bloque 9** 🔧: **Pruebas con móvil** (2026-12-24): con el SDK de Android en el disco WD Red se compila la APK y se prueba en emuladores de Android 10 y 16 contra un servicio de pruebas (`scripts/emulador/`): aprobar con huella, origen, A1, A2, A3, A4, «No he sido yo», alias, aviso de móvil nuevo, A8 y los canales de aviso; **21 comprobaciones correctas en Android 10** y las equivalentes en Android 16. En la VM pasan `prueba-fase1.sh`, `prueba-pam.sh`, `prueba-gdm-pam.sh`, `prueba-pam-fallos.sh`, `prueba-red-team-dinamica.sh`, `prueba-actualizador.sh` y `prueba-firma.sh`. **Falta, con móvil real o PC con escritorio:** ver [pruebas-reales.md](pruebas-reales.md) (GDM y bloqueo reales, sudo/polkit/ssh con móvil, la causa del punto gris en el Pixel, U5 con un `.deb` real, pruebas 48 y 54) **2026-12-24:** probadas con un **A7 real** (app de depuración al lado de la oficial, que no se tocó) la vinculación con huella real y las medidas de reconexión; probado **3.3 con la pila real de `gdm-password` y `login`** (`scripts/prueba-inicio-estricto.sh`, 13 comprobaciones, móvil simulado); los guiones que tocan el sistema se niegan a ejecutarse fuera de una VM
  - *Por qué en este lugar:* Probar una vez, con todo lo anterior hecho, en lugar de repetir
- **Bloque 10** 🔧: **Análisis línea a línea** (2026-12-24): [instalacion-y-resto.md](analisis/instalacion-y-resto.md). 4.1 completo (I1 `pre-remove` podía dejar sudo roto, I2 token de GNOME, I3, I4 `curl` solo HTTPS: corregidos y probados con `prueba-preremove.sh`); 4.4 casi completo (Updater, Keys, Link, manifiesto), 4.2, 4.3 y 4.5 **parciales** (el documento dice qué se leyó y qué no). De paso, **el punto 7.1 ya estaba hecho** en el código (manifiesto cerrado, enlace solo en depuración, toques tapados, aviso de depuración USB). Pendiente: relectura de `mobilelogin-settings`, `proto` a fondo y `phone-sim` **4.5 (2026-12-24):** revisados los guiones de prueba y la CI: `red-team.sh` borraba `/run/mobilelogin` del servicio instalado y los de PAM crean usuarios y servicios; ahora se niegan fuera de una VM. `phone-sim` no usa `unwrap`/`expect`. Sin releer a fondo `phone-sim` ni el dibujo de las páginas de la interfaz
  - *Por qué en este lugar:* Se hace sobre el código ya cambiado; `android/` el último y más grande
- **Bloque 11** 🔧: **Root protegido, fase 2** (2026-12-24): hecha la **comprobación de seguridad de solo lectura** (`mobilelogin-gdm diag`, sección «Comprobación de seguridad» en «Dónde usar el móvil»: R1, sudo y polkit, contraseña de root, `NOPASSWD`, `timestamp_timeout`, reglas de polkit, SSH como root, grupos `docker`/`lxd`/`disk`, LUKS, Secure Boot, actualizaciones automáticas), con avisos que no cambian nada. **No hecho a propósito:** los interruptores que *modifican* el sistema (bloquear root, `visudo`, `sshd_config`, grupos) cada uno puede dejar el equipo sin acceso y piden **probar el modo de recuperación en cada distribución** (hoy no está probado en ninguna, ver 3.5). **3.3 decidido por el usuario el 2026-12-24 («sí, a elección del usuario, pero debe poder hacerse») y hecho:** «contraseña y móvil» en la pantalla de inicio y de bloqueo (`mobilelogin-gdm strict gdm --confirmado`, quita la entrada solo con el móvil) y en la consola de texto (`strict login --confirmado`), siempre opcional, nunca incluido en `all`, con diálogo de confirmación en la app y avisos de recuperación; probado en la VM (12 comprobaciones nuevas en `prueba-gdm-pam.sh`), **sin probar con un GDM real y un móvil** (ver pruebas-reales.md). **R3, R4 y R6 hechos como interruptores opcionales** (2026-12-24; «Endurecimiento opcional» en «Dónde usar el móvil», `mobilelogin-gdm harden`): sudo y polkit sin recordar la autorización (`/etc/sudoers.d/zz-mobilelogin` validado con `visudo`, regla de polkit `AUTH_ADMIN`), quitar un móvil solo con administrador (`REVOKE_ADMIN_ONLY` en `/etc/mobilelogin/daemon.conf`, el demonio lo lee en cada uso) y actualizaciones automáticas; probado con `scripts/prueba-endurecer.sh` (15 comprobaciones) y un test; la interfaz solo se ha arrancado en Broadway
  - *Por qué en este lugar:* Exige R1/R2/U1–U4 corregidos, vuelta atrás probada (5) y recuperación comprobada (9)
- **Bloque 12** 🔧: **Otras distribuciones y publicación** (2026-12-24): `scripts/distros/probar-distro.sh DISTRO` arranca una imagen cloud (**sin escritorio**) con QEMU/KVM en el disco WD Red, compila dentro, construye e instala el paquete, comprueba el servicio y SELinux, recorre `mobilelogin-gdm` y `diag`, desinstala y pasa `prueba-pam.sh`, `prueba-gdm-pam.sh` y `prueba-pam-fallos.sh`. **Debian 13 (.deb), Ubuntu Server 26.04 (.deb), Fedora 44 (.rpm, SELinux Enforcing) y openSUSE Tumbleweed (.rpm, zypper): todo correcto** (18 + 22 + 4 en Debian y Ubuntu, 18 + 19 + 4 en Fedora y 18 + 18 + 4 en openSUSE; servicio activo; sin avisos SELinux en Fedora; sin líneas PAM tras desinstalar en las cuatro). Arregló de paso fallos de las propias pruebas (rutas `lib64`, `auth include system-auth`, servicios PAM en `/usr/lib/pam.d` de openSUSE, `useradd` fuera del PATH en Debian, un aviso que solo aplica con polkit); en openSUSE `pamtester` no existe y se usa un sustituto mínimo (`scripts/distros/pamtester-mini.c`). **Arch Linux** (sin paquete: se compila y se pasan las pruebas de PAM; `pamtester` se sustituye por el mínimo): `prueba-pam.sh` 18/18, `prueba-pam-fallos.sh` 4/4 y el módulo PAM compila; en `prueba-gdm-pam.sh` solo fallaban las partes que suponen `gdm-password` y `sudo-i` (un servidor mínimo no los tiene) y ya se saltan. **Falta:** variantes con escritorio (GDM real, bloqueo, KDE/Kubuntu), el repositorio firmado con GPG (APT/DNF), móvil fuera de la red local, mDNS propio sin avahi, y toda la publicación oficial en Debian (apartado 5 de la hoja de ruta: paquete fuente `debian/`, compilar sin red con los crates de la distro, quitar el actualizador, la APK y el cortafuegos del paquete, `lintian`, ITP y patrocinador): son decisiones y trámites externos *(Por qué en este lugar: Se hace con el código ya estable y analizado)* **mDNS sin avahi (2026-12-24):** `mobilelogin-mdns` responde por sí mismo si no hay avahi y cede el anuncio a avahi si aparece; comprobado con el A7 real (dirección guardada equivocada → encontró el PC en 2,6 s; sin el responder, no) y con 16 comprobaciones de los paquetes (`scripts/prueba-mdns.py`); Debian 13 sin avahi instala el paquete y pasa las pruebas de PAM (18, 26 y 4). Falta probar que renueve el anuncio al cambiar la IP
- **Bloque 13** ⬜: **Root protegido, fase 3 (TPM) y Bluetooth** — no empezado: ambos son prototipos aparte que piden hardware (TPM 2.0, Bluetooth en PC y móvil) y una decisión tuya sobre si merecen la pena (Bluetooth añade superficie de ataque; el TPM solo detecta, no impide) *(Por qué en este lugar: Prototipos aparte, a decidir)*
- **Bloque 14** 🔧: **Al final:** 7.1 (endurecer la app contra peticiones falsas) **ya estaba hecho** en el código (ver bloque 10). **7.2, la auditoría red team externa e independiente, no la puede hacer este trabajo:** hace falta alguien ajeno. La matriz de 75 pruebas y los scripts están listos para dársela (`docs/red-team.md`, `scripts/red-team.sh`)
  - *Por qué en este lugar:* Pedido así para no perder el control del móvil de pruebas

R3, R4 y R6 (opciones de `auth_admin`, quitar móviles solo con administrador y actualizaciones
automáticas) se hacen dentro del bloque 11, porque son interruptores de esa pantalla.

**Limpieza cuando esté todo hecho:**

- Quitar de este documento lo ya implementado.
- Borrar `docs/propuestas.md`, `docs/maqueta/app-movil.html` y `CLAUDE.md` cuando no quede nada
  pendiente (el repositorio es público).
- Borrar las ramas que ya no se usen.
