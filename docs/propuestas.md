# Propuestas e ideas (sesión del 2026-12-22)

Documento único de análisis y propuestas. **Nada de esto está implementado: no se ha cambiado
código.** Los hallazgos salen de leer el código salvo que se diga que se probaron.

## ⚠️ Limpieza pendiente (hacer desde el PC)

- [ ] Borrar los archivos de las releases antiguas.
- [ ] Borrar las ramas que ya no hacen falta.

**Releases antiguas (v0.2.6 a v0.3.2):** se quiso borrar sus archivos conservando las releases.
No se pudo desde la sesión (GitHub devuelve 403). Se hace desde el PC con `gh`:

```bash
R=flowmaticc/mobilelogin
for tag in v0.3.2 v0.3.1 v0.3.0 v0.2.8 v0.2.7 v0.2.6; do
  gh release view "$tag" --repo "$R" --json assets --jq '.assets[].name' |
  while read -r f; do
    gh release delete-asset "$tag" "$f" --repo "$R" --yes </dev/null
  done
done
```

**Ramas (2026-12-22):** la PR #24 ya está fusionada y todo el trabajo está en `main`. Falta borrar
las ramas antiguas (desde la sesión da 403). Desde el PC, en el repositorio; `--merged` hace que
solo liste las ya incluidas en `main`:

```bash
git checkout main && git pull && git fetch --prune
git branch -r --merged origin/main --format='%(refname:lstrip=3)' | grep -vxE 'main|HEAD' |
  xargs -r git push origin --delete
```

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
11. [Pendiente y orden sugerido](#11-pendiente-y-orden-sugerido)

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
| Leído | módulo PAM, `mobilelogin-gdm`, casi todo el demonio y la base de datos, `mobilelogin-ctl`, `packaging/`, `install.sh`, app de escritorio y app Android |
| **No revisado** | `attest.rs`, casi todo `crates/proto`, CI, simulador y scripts de prueba |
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

## 7. Experiencia de usuario y fallos

No reproducidos en un PC ni en un móvil. U5 lo observó el usuario.

### Riesgo de quedarse fuera

| # | Qué pasa | Propuesta |
| --- | --- | --- |
| U1 | La app dice que, si pierdes el móvil, entres por la consola y elijas «Solo contraseña». Con `sudo` y polkit en modo estricto no se puede: ambos piden el móvil. Solo queda el modo de recuperación, como dice bien `modo-estricto.md` | Corregir la nota de «Dónde se usa» y el diálogo de activación |
| U2 | Se puede activar «Contraseña y móvil» sin ningún móvil vinculado o conectado, desde la app o la terminal | Avisar de que se perderá el acceso ya, y pedir confirmación |
| U3 | Al quitar el último móvil, la app dice «Podrás volver a añadirlo cuando quieras». En modo estricto, añadir uno exige el móvil | Aviso específico en ese caso |
| U4 | En modo estricto, si el móvil no está conectado en ese instante (tarda hasta 60 s en reconectar en segundo plano), se deniega sin esperar | Esperar un tiempo a que conecte |

### Seguridad

| # | Gravedad | Qué pasa | Propuesta |
| --- | --- | --- | --- |
| S1 | Alta | SSH en «Móvil o contraseña»: la línea del móvil va antes de la contraseña, así que quien intente entrar por SSH con tu usuario hace sonar tu móvil **sin saber la contraseña**, y si apruebas, entra. La solicitud dice «sshd» y no muestra desde dónde | Para SSH, ofrecer solo «contraseña y móvil», o avisar; mostrar la IP de origen |
| S2 | Media | Quien fotografíe el QR de vinculación antes que tú (5 minutos) puede vincular su móvil a tu usuario. El PC no pide confirmar cuál se ha vinculado | Confirmar en el PC un código que muestre el móvil |
| S3 | Información | Las solicitudes repetidas pueden llevar a aprobar por cansancio | Limitar la frecuencia y ofrecer «No he sido yo» |

S1 requiere que SSH admita contraseña o `keyboard-interactive`.

### Fallos probables en el móvil

| # | Qué pasa | Dónde |
| --- | --- | --- |
| A1 | Con la app a la vista, una segunda solicitud mientras se muestra otra no aparece: la pantalla no atiende el nuevo aviso y no hay notificación | `ApprovalActivity`, `LinkService.onRequest` |
| A2 | Si la pantalla de aprobación se gira o se recrea, no vuelve a pedir la huella y no hay forma de aprobar | `ApprovalActivity` (`asked`) |
| A3 | Cualquier interrupción de la huella (tiempo, bloqueo por intentos, salir) se envía como **rechazo** | `ApprovalActivity.ask` |
| A4 | Anota «Aprobado» antes de que el PC lo confirme; si el envío falla, no se avisa | `Hub.reply`, `Link.send` |
| A5 | Sin permiso de cámara, sugiere abrir el QR con la cámara del sistema, que la app no admite y la app del PC desaconseja | `ScanActivity` |
| A6 | Al vincular no se fuerza la Wi-Fi como en la conexión normal: en una Wi-Fi sin Internet puede salir por datos y fallar | `MainActivity.pair` |
| A7 | Si se deniega dos veces un permiso, el botón del asistente deja de hacer nada | `WizardActivity` |
| A8 | Cualquier rechazo al conectar detiene los reintentos hasta reiniciar el servicio de la app | `LinkService.Worker` |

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

### Avisos sobre el móvil (no bloquean)

Informan para que el usuario decida. Se muestran en el PC y en la app, se pueden descartar y no
cambian qué puede aprobar el móvil. Lo que hoy se rechaza al vincular se sigue rechazando.

| Aviso | Cómo saberlo | Fiabilidad |
| --- | --- | --- |
| Parche de seguridad antiguo (por ejemplo, más de 12 meses) | Al vincular, en la atestación; después, lo dice la app | Verificado solo al vincular |
| Atestación sin comprobar contra la lista de revocación (sin Internet) | El PC ya lo anota; falta mostrarlo | Alta |
| Certificado revocado **después** de vincular | El PC repite la consulta de vez en cuando, cuando tiene Internet | Alta |
| Se ha vinculado un móvil nuevo | El PC avisa en el escritorio y a los otros móviles | Alta |
| Móvil sin usar desde hace meses: ¿quitarlo? | Última conexión, en el PC | Alta |
| Varias solicitudes rechazadas o «No he sido yo» seguidas | Registro del PC; sugiere cambiar la contraseña | Alta |
| Las huellas del móvil han cambiado y hay que volver a vincular | Android invalida la clave; la app lo explica | Alta |
| Depuración USB activada | Lo comprueba la app (ver 7.1 de la hoja de ruta) | Orientativa |

«Orientativa» y lo que «dice la app» puede falsearse en un móvil ya comprometido: un aviso ausente
no garantiza que el móvil sea seguro.

Primero propondría: móvil nuevo vinculado, parche antiguo y revocación posterior.

## 8. Versiones y actualizaciones

### Cómo va hoy

| Tema | Situación |
| --- | --- |
| Versión de protocolo | `1` (ALPN `mobilelogin/1`). Se comprueba al vincular y al leer el QR, no al conectar |
| App del móvil | El PC le ofrece su APK si la del móvil es más antigua. No hay versión mínima |
| Mensajes desconocidos | El móvil los ignora; el PC cierra la conexión |
| PC | Busca en GitHub a los 5 min de arrancar (más hasta 15 min al azar) y cada 6 h. Instala solo si la firma es válida |
| Límite | La APK llega por la conexión ya iniciada: si se rompe, el móvil no puede actualizarse desde el PC |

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

| Situación | Qué debe pasar |
| --- | --- |
| Protocolo N y N-1 | El móvil nuevo habla el antiguo: todo funciona. Las funciones nuevas se ocultan |
| El móvil está dos o más protocolos por delante | No se puede evitar con N-1. Antes de actualizar, la app debe mirar la versión de sus PC y avisar de que dejarán de funcionar |
| Actualizar el PC sin Internet | Copiar el paquete firmado a mano (USB) e instalarlo |
| Idea opcional: el móvil le pasa el paquete al PC | El PC verifica la firma y pide permiso de administrador. Añade superficie de ataque: estudiar aparte |

Con varios PC, el móvil debe ser compatible con **todos** antes de actualizarse solo.

### Pruebas obligatorias antes de publicar

- Móvil anterior con PC nuevo, y móvil nuevo con PC anterior: conectar, aprobar y actualizar.
- Actualización del PC que falla a medias o deja el servicio sin arrancar.
- Modo estricto durante todas ellas, comprobando que la recuperación funciona.

Ninguna regla garantiza que no haya un fallo: la recuperación desde el arranque debe estar
probada antes de activar el modo estricto.

## 9. Otros dispositivos (solo idea)

No es una propuesta de trabajo.

| Dispositivo | Valoración | Pega |
| --- | --- | --- |
| Llave FIDO2 | La mejor alternativa; ya funciona en Linux con `pam_u2f` | No muestra qué apruebas. Su `sufficient` habitual salta el modo estricto (R1) |
| Tableta u otro Android | Viable con huella y atestación | Sin actualizaciones es peor opción |
| Tarjeta inteligente (PIV, DNIe) | Viable con PIN | Lector y configuración |
| iPhone o iPad | Viable | Otra app y otra verificación |
| Reloj | Regular | PIN y desbloqueado mientras se lleva |
| Lector del PC | Cómodo, seguridad variable | No es un segundo dispositivo |
| TOTP | Respaldo sin red | Secreto en el PC y vulnerable a engaños |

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

## 11. Pendiente y orden sugerido

1. **No dejar a nadie fuera:** R1, R2, U1–U4 y las reglas del apartado 8.
2. **Acceso de terceros:** S1 (SSH) y S2 (QR).
3. **Cada aprobación:** A1–A4.
4. Actualizaciones (apartado 8), U5 y rediseño.
5. Root protegido, fases 2 y 3, y Bluetooth.

La hoja de ruta general está en [hoja-de-ruta.md](hoja-de-ruta.md).

**Limpieza cuando esté todo hecho:**

- Quitar de este documento lo ya implementado.
- Borrar `docs/propuestas.md`, `docs/maqueta/app-movil.html` y `CLAUDE.md` cuando no quede nada
  pendiente (el repositorio es público).
- Borrar las ramas que ya no se usen.
