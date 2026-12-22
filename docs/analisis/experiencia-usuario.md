# Experiencia de usuario: fallos, riesgos y mejoras

Revisión de la versión 0.3.3, hecha **solo leyendo el código**: nada de esto está reproducido en
un PC o un móvil. No se ha cambiado código; las soluciones son propuestas. Complementa los
hallazgos R1–R7 de [propuesta-root-protegido.md](../propuesta-root-protegido.md).

Leído: app de escritorio, app Android (salvo `Ui.kt` y `Keys/Biometric`, vistos antes), PAM,
`mobilelogin-gdm` y demonio. No leído: `attest.rs` y `crates/proto`.

## Riesgo de quedarse fuera

| # | Qué pasa | Propuesta |
| --- | --- | --- |
| U1 | La app dice que, si pierdes el móvil, entres por la consola y elijas «Solo contraseña». Con `sudo` y polkit en modo estricto no se puede: ambos piden el móvil. Solo queda el modo de recuperación, como dice bien `modo-estricto.md` | Corregir la nota de «Dónde se usa» y el diálogo de activación |
| U2 | Se puede activar «Contraseña y móvil» sin ningún móvil vinculado o conectado, desde la app o la terminal | Avisar de que se perderá el acceso ya, y pedir confirmación |
| U3 | Al quitar el último móvil, la app dice «Podrás volver a añadirlo cuando quieras». En modo estricto, añadir uno exige el móvil | Aviso específico en ese caso |
| U4 | En modo estricto, si el móvil no está conectado en ese instante (tarda hasta 60 s en reconectar en segundo plano), se deniega sin esperar | Esperar un tiempo a que conecte |

## Seguridad

| # | Gravedad | Qué pasa | Propuesta |
| --- | --- | --- | --- |
| S1 | Alta | SSH en «Móvil o contraseña»: la línea del móvil va antes de la contraseña, así que quien intente entrar por SSH con tu usuario hace sonar tu móvil **sin saber la contraseña**, y si apruebas, entra. La solicitud dice «sshd» y no muestra desde dónde | Para SSH, ofrecer solo «contraseña y móvil», o avisar; mostrar la IP de origen |
| S2 | Media | Quien fotografíe el QR de vinculación antes que tú (5 minutos) puede vincular su móvil a tu usuario. El PC no pide confirmar cuál se ha vinculado | Confirmar en el PC un código que muestre el móvil |
| S3 | Información | Las solicitudes repetidas pueden llevar a aprobar por cansancio | Limitar la frecuencia y ofrecer «No he sido yo» |

S1 requiere que SSH admita contraseña o `keyboard-interactive`.

## Fallos probables en el móvil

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

## Mejoras de uso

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

## Orden que propondría

1. S1 y U1–U3: pueden dar acceso a otro o dejar al usuario fuera.
2. A1–A4: afectan a cada aprobación.
3. S2 y el resto.

## U5. Tras actualizar, la app de escritorio sigue mostrando la versión anterior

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
