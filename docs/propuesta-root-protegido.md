# Propuesta: modo «Root protegido»

Estado: **fase 1 documentada** (este documento). **No hay cambios en el código.**

1. [Principio: decide el usuario](#1-principio-decide-el-usuario)
2. [Auditoría del código actual](#2-auditoría-del-código-actual)
3. [Fase 1: endurecimiento](#3-fase-1-endurecimiento)
4. [Fase 1: diagnóstico de solo lectura](#4-fase-1-diagnóstico-de-solo-lectura)
5. [Fases siguientes](#5-fases-siguientes)
6. [Otras vías de conexión](#6-otras-vías-de-conexión)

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

| Alcance | Ficheros |
| --- | --- |
| Leído | módulo PAM, `mobilelogin-gdm`, casi todo el demonio y la base de datos, `mobilelogin-ctl`, scripts y unidades de `packaging/`, `install.sh`; en Android: claves, huella, pantalla de aprobación, notificaciones y manifiesto |
| Leído en parte | app de escritorio |
| **No revisado** | `attest.rs`, `crates/proto`, el resto de la app Android, CI, el simulador y los scripts de prueba |
| Ejecutado | `cargo test --workspace`: 30 tests, todos correctos |

### Hallazgos

| # | Gravedad | Hallazgo | Comprobado |
| --- | --- | --- | --- |
| R1 | Alta, depende de la configuración | El modo estricto se puede saltar en Debian/Ubuntu si hay un `sufficient` en `common-auth` | Sí, con servicios PAM de prueba |
| R2 | Alta | Modo estricto en `sudo` sin polkit: se desactiva desde las ventanas de administrador solo con la contraseña | Por lectura |
| R3 | Media | Tras autorizar una vez, polkit no vuelve a preguntar durante unos minutos | Por lectura |
| R4 | Media | Un proceso del usuario puede quitar sus móviles sin contraseña y dejarle sin `sudo` | Por lectura |
| R5 | Media | La solicitud no muestra la orden que se va a ejecutar | Por lectura |
| R6 | Información | Las actualizaciones automáticas instalan como root lo que firme la clave del proyecto, sin huella | Por lectura |
| R7 | Baja | Nombres de usuario con `@`, `\` o `$` (dominios) no pueden usar el móvil | Por lectura |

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

| Riesgo si pierdes el móvil, la red o el servicio | No hay `sudo` ni ventanas de administrador. Recuperación: [modo-estricto.md](modo-estricto.md) |
| --- | --- |

### 3.2 Cerrar las vías que esquivan la huella

| Protege contra | Cómo activarlo | Cómo deshacerlo | Riesgo |
| --- | --- | --- | --- |
| `su` y la consola como root | `sudo passwd -l root` | `sudo passwd -u root` | Puede dejar inservible el modo de recuperación (ver 3.5) |
| `sudo` recordado | `sudo visudo -f /etc/sudoers.d/zz-estricto` con `Defaults timestamp_timeout=0` | Borrar ese fichero | Una huella por cada orden |
| Reglas sin contraseña | Quitar `NOPASSWD` y `!authenticate` con `visudo` | Volver a ponerlas | Fallan las tareas automáticas que las usen |
| SSH como root | `PermitRootLogin no` en `/etc/ssh/sshd_config.d/00-estricto.conf` y reiniciar SSH | Borrar ese fichero | Sin acceso remoto como root |
| Grupos equivalentes a root | `sudo gpasswd -d USUARIO docker` (igual con `lxd`, `disk`) | `sudo gpasswd -a USUARIO docker` | El usuario necesitará `sudo` para usarlos |

Las claves SSH de un administrador abren su sesión sin móvil, pero para ser root necesita `sudo`.
Los programas SUID y los fallos del sistema también pueden dar root: mantén el equipo al día.

### 3.3 Robo del portátil o acceso físico

| Medida | Cómo | Riesgo |
| --- | --- | --- |
| Disco cifrado (LUKS) | Al instalar el sistema; añadirlo después exige copia de seguridad | Sin la clave se pierden los datos |
| Secure Boot | En la BIOS/UEFI | Algunos controladores dejan de cargar |
| Contraseña de GRUB | `grub-mkpasswd-pbkdf2` y la documentación de tu distribución | Mal puesta, la pide en cada arranque |
| Contraseña de BIOS y sin arranque USB | En la BIOS/UEFI | Si se olvida, puede requerir servicio técnico |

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

| Opción | Riesgo que se asume |
| --- | --- |
| Contraseña y huella también al iniciar sesión y en la consola de texto | Sin móvil no se entra de ninguna forma normal; solo desde el arranque |
| Modo estricto solo para ciertos usuarios (hoy es para todo el equipo) | Los demás quedan sin esa protección |
| Contraseña y huella también con SSH por clave pública | Fallan las conexiones automáticas |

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

| Vía | Valoración |
| --- | --- |
| Wi-Fi o cable en la red local | La actual |
| **Bluetooth** | **Viable, la siguiente a estudiar.** El mismo TLS y las mismas firmas por encima; no se confía en el cifrado del emparejamiento Bluetooth |
| VPN propia (WireGuard) para usarlo fuera de casa | Viable sin abrir puertos a Internet; hay que probar cómo elige red la app |
| Cable USB entre móvil y PC | Posible, con trabajo aparte (compartir red por USB o modo accesorio). Sin depuración USB: con `adb`, nunca |
| Puerto abierto en el router o servidor intermediario | Descartado: expone el PC o hace depender de un tercero |
| NFC, Wi-Fi Direct | Descartados: pocos PC tienen NFC y Wi-Fi Direct es complejo sin aportar mucho |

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
