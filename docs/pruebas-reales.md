# Pruebas con móvil: qué está automatizado y qué falta a mano

Estado a 2026-12-24. **✅ emulador** = lo comprueba `scripts/emulador/pruebas-app.sh` con la APK de depuración en un
emulador de Android 10 (API 29) y uno de Android 16 (API 36.1), contra un `mobilelogind` de pruebas en el PC con la huella
virtual del emulador. **☐** = falta, y necesita un móvil real, un PC con escritorio o una persona.
El emulador **no** prueba la atestación de hardware (el servicio de pruebas acepta la de software con `--allow-unattested`),
ni el StrongBox, ni el aspecto real en el launcher.

Antes de activar «contraseña y móvil» en un PC real, dejar una terminal de root abierta (ver [modo-estricto.md](modo-estricto.md)).

## 1. Aprobar y rechazar

- ✅ emulador: vincular con el enlace de depuración, aprobar con la huella y ver el origen («desde 203.0.113.9») en la huella.
- ✅ emulador: **A3** cerrar la huella no rechaza; la pantalla sigue con «Usar la huella», que la vuelve a pedir.
- ✅ emulador: **A2** girar la pantalla con la aprobación abierta vuelve a pedir la huella.
- ✅ emulador: **A1** una segunda solicitud con la pantalla abierta tiene su notificación y sale en «Por aprobar».
- ✅ emulador: **A4** el registro dice «Aprobación enviada…» y luego «aceptó la respuesta».
- ☐ Pantalla de inicio y de bloqueo de GNOME con un móvil real (aprobar con la huella, rechazar, contraseña sin tocar el móvil).
- ☐ Con el móvil bloqueado y la pantalla apagada, la solicitud enciende la pantalla (full-screen intent) y pide la huella.

- ✅ **3.3 con la pila real de GDM y de la consola** (VM, móvil simulado, `scripts/prueba-inicio-estricto.sh`, 13 comprobaciones): con `strict gdm`, `gdm-password` solo deja entrar con contraseña buena **y** el móvil aprobando; sin móvil, con el móvil rechazando o con contraseña mala, no; `gdm-ovirtcred` desaparece; `off` lo deja con la contraseña sola. Igual con `login`.
- ☐ **3.3 con el saludo gráfico de GDM y un móvil real** (el script solo pasa por la pila de autenticación): `sudo mobilelogin-gdm strict gdm --confirmado` con un móvil real: la pantalla de inicio y el bloqueo piden la contraseña **y** la huella; sin móvil no se entra; entrar solo con el móvil ya no vale; `off gdm` lo deja como estaba. Igual con `strict login` en una consola (Ctrl+Alt+F3). Con una terminal de root abierta.

- ☐ **Endurecimiento opcional** (interruptores de «Dónde usar el móvil»): con la interfaz y `pkexec` reales, activar y desactivar cada uno; con «sudo no recuerda la autorización» y «contraseña y móvil», cada `sudo` pide el móvil. (✅ el script en la VM: `scripts/prueba-endurecer.sh`.)

## 2. sudo, polkit y SSH (en un PC con escritorio, con móvil real)

- ✅ VM con móvil simulado: toda la matriz de `scripts/prueba-pam.sh` (aprobar, rechazar, sin móvil, sin respuesta, otro usuario).
- ☐ `sudo true` y una ventana de administrador con el móvil real.
- ☐ `ssh` desde otro equipo: la solicitud muestra «desde la IP …» (S1) y el aviso al elegir ese modo. (La IP de origen llega al
  móvil: ✅ emulador y `prueba-fase1.sh`; falta el caso real con `sshd`.)
- ☐ «Contraseña y móvil» con el móvil en segundo plano: espera hasta 12 s a que reconecte (U4). (✅ VM con simulador.)
- ☐ La app de escritorio avisa de R1 (un `sufficient` previo), R2 (solo uno de sudo y polkit en estricto) y U2 (sin móvil).

## 3. Vinculación

- ✅ emulador: **actualizar desde GitHub** (v0.3.3 real): firma Ed25519 buena → llega al instalador de Android; clave cambiada → «firma no válida».
- ✅ emulador: vincular, y el **otro móvil recibe el aviso** «Se ha vinculado un móvil nuevo».
- ✅ emulador: **alias** de un PC (pulsación larga; el nombre real queda debajo).
- ✅ emulador: **A8** revocar el móvil en el PC → la app dice «Este PC ya no acepta este móvil».
- ☐ La app de escritorio pregunta «¿Es tu móvil?» (S2) y «No lo reconozco: quitarlo» lo quita.
- ☐ **A5** denegar la cámara → el texto lleva a los ajustes. **A6** vincular con un wifi sin Internet. **A7** denegar dos veces un
  permiso del asistente → abre los ajustes.
- ☐ **A8** un rechazo pasajero del PC (no «revocado») se reintenta solo.

## 4. Avisos y abuso (S3, A9)

- ✅ emulador: «No he sido yo» rechaza y el PC lo anota (`request_reported`).
- ✅ VM: más de 10 solicitudes por minuto → se pide la contraseña sin molestar al móvil.
- ✅ emulador: sin solicitudes pendientes no queda ningún aviso de solicitud; la notificación permanente usa el canal
  «conexion-ok» con el PC conectado; los avisos de la app usan el canal nuevo sin punto.
- ✅ **Causa del punto gris del Pixel** (2026-12-24, `dumpsys notification` por adb inalámbrico): el canal `conexion` de la notificación
  permanente tiene `mShowBadge=true` en el Pixel 10 (se creó en una versión antigua; Android no cambia un canal ya creado). Corregido
  en el código con canales nuevos (`espera`, `conexion-ok`, `avisos-app`) que no ponen punto. ✅ en el emulador con una instalación nueva (canales sin punto, notificación verde). ☐ Falta, con la APK **publicada** instalada sobre
  la 0.3.3 en el Pixel: que el punto desaparezca (borra el canal viejo) y ver el verde en el cajón. Ver A9 en [propuestas.md](propuestas.md).

## 5. Actualizaciones

- ✅ VM: `scripts/prueba-actualizador.sh` (versión buena, versión que no arranca con vuelta atrás, versión ya fallida, sin copia
  previa con «contraseña y móvil», sin Internet) y `scripts/prueba-firma.sh`.
- ☐ Con la app de escritorio abierta, actualizar el `.deb` → franja «MobileLogin se ha actualizado» (U5); «Reiniciar» vuelve a la
  misma página; con un diálogo abierto no reinicia. (La app arranca sin errores en Broadway: ✅.)
- ☐ Actualizar con un `.deb` real que no arranca: vuelve a la anterior.

## 6. Pruebas dinámicas del red team (docs/red-team.md)

- ✅ 12, 17, 27 y 68 (`scripts/prueba-red-team-dinamica.sh`).
- ☐ 48: el token de entrada solo llega a `gnome-shell` (necesita una sesión de GNOME con D-Bus).
- ☐ 54: la app rechaza una actualización de la APK con trozos alterados.

## Probar en un móvil real SIN tocar la app oficial

La APK de depuración se instala **al lado** de la oficial (nombre de paquete `org.mobilelogin.app.debug`, otra firma), así que no
toca la app instalada ni sus claves ni su vinculación. Para el PC de pruebas se usa un `mobilelogind` propio con
`--allow-unattested` (en otro puerto), que acepta la atestación de una app de depuración. Se vincula con el enlace de
depuración (`adb shell am start -a android.intent.action.VIEW -d 'mobilelogin://pair?d=…' org.mobilelogin.app.debug`), sin
cámara. Sirve para medir la detección del PC (3.1) y para probar la huella real.

## Cómo repetir lo automatizado

```bash
scripts/emulador/compilar-apk.sh        # compila la APK de depuración con el SDK de ML_ANDROID_DIR
# con el emulador arrancado, vinculado y con huella (ver el principio de pruebas-app.sh):
scripts/emulador/pruebas-app.sh
```
