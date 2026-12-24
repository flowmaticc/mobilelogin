# Novedades por versión

Cada versión publicada lleva aquí lo que cambió y lo que se corrigió. Estas notas son también la
descripción de cada versión en «Releases» (`scripts/notas-version.sh vX.Y.Z`). Al preparar una versión
nueva, se añade su sección **antes** de firmarla y publicarla.

## v0.3.6

(Las versiones 0.3.4 y 0.3.5 no llegaron a publicarse: esta incluye todo lo suyo y además lo siguiente.)

**Novedades**
- **«Buscar actualización» en el móvil pregunta primero a tus PC** si traen una app más nueva y, si la traen, se la descargas por la Wi-Fi sin gastar datos; solo si ninguno responde mira en GitHub. (Un PC con versión anterior a esta no contesta y el móvil pasa a GitHub.)
- **Las tarjetas del Resumen son botones:** en el móvil, «PC conectados» lleva a «Mis PC»; en la app de escritorio, «Móviles conectados» lleva a «Móviles» y «Red actual» a «Redes de confianza».
- **La app del móvil tiene ahora el mismo diseño que el programa de escritorio:** gris cálido y naranja, tarjetas con borde fino, iconos de trazo, píldoras de estado (Conectado / Sin conexión), cabecera con el logo y barra inferior con iconos. Afecta a Resumen, Mis PC, Actividad, Ajustes, la pantalla de aprobar (código grande y datos de la solicitud en tarjetas) y los diálogos.
- Resumen: tarjeta de estado y tres cifras (PC conectados, por aprobar, red).


**Corregido**
- **La app rechazaba sola** una solicitud cuando la huella se interrumpía (pantalla apagada, tiempo, tocar fuera): el PC mostraba «Acceso rechazado en el móvil» sin que tocaras nada. Ahora solo rechaza el botón «Rechazar»; la solicitud sigue pendiente y hay un botón «Usar la huella».
- **El anuncio del PC en la red (mDNS) se reiniciaba cada 5 segundos** desde la 0.3.1 en Ubuntu 26.04 y dejaba trazas de «error del sistema».
- «Contraseña y móvil» ya no se puede activar si hay una línea antes de la contraseña que se salta el móvil (por ejemplo, `pam_u2f` con `sufficient`); `@include common-auth` pasa a `substack`.
- Nombres de usuario de dominio (`ana@empresa.com`, `PC$`) pueden usar el móvil.
- Al desinstalar, si MobileLogin no pudo quitarse de una pila PAM, se quita su línea para no dejar sin `sudo`.
- La app del móvil: una segunda solicitud con la pantalla abierta ya aparece; al girar la pantalla vuelve a pedir la huella; sin permiso de cámara lleva a los ajustes de la app; un rechazo pasajero del PC se reintenta; las notificaciones de la app ya no ponen punto sobre el icono.

**Novedades**
- **De dónde viene cada solicitud:** la IP de quien intenta entrar por SSH se ve en el móvil. Avisos al elegir «Móvil o contraseña» en SSH.
- **«No he sido yo»** (pantalla y notificación): se anota en el PC. El PC deja de molestar al móvil pasadas 10 solicitudes por minuto.
- Al vincular un móvil, la app de escritorio pregunta «¿Es tu móvil?» y los otros móviles reciben un aviso.
- **Alias por PC** en el móvil, lista «Por aprobar» y botón «Reintentar».
- **El PC se actualiza con vuelta atrás:** guarda el paquete anterior y, si el nuevo no arranca, vuelve a él y no lo reintenta. Si no hay Internet al arrancar, vuelve a buscar a los 10 minutos.
- La app de escritorio avisa cuando el programa se ha actualizado, con un botón «Reiniciar».
- App de escritorio: botón «Probar ahora», «Comprobación de seguridad» (qué deja pasar sin el móvil), resumen que mira también móviles y modo estricto, listas sin parpadeo.
- En «contraseña y móvil», el PC espera hasta 12 segundos a que reconecte un móvil vinculado.
- **El PC se anuncia en la red aunque no haya avahi** (servidores y distribuciones mínimas): `mobilelogin-mdns` responde por sí mismo (solo Python estándar) y cede el anuncio a avahi si aparece. Comprobado con un Samsung A7: con una dirección guardada equivocada, el móvil encontró el PC y la corrigió.
- **El móvil vuelve a conectar antes cuando el servicio del PC se reinicia:** si la conexión es rechazada ya no pierde 6 s buscando por mDNS en cada intento, y espera menos entre los primeros reintentos (medido en un Samsung A7: de hasta 126 s a unos segundos en caídas cortas; ver `docs/medidas-reconexion-a7.md`).
- **Móvil: actualización desde GitHub** (Ajustes › «Buscar actualización en GitHub»): comprueba la firma Ed25519 del proyecto y la suma antes de entregar la APK a Android.
- **Móvil rediseñado en secciones:** Resumen, Mis PC, Actividad y Ajustes.
- **Contraseña y móvil también al iniciar sesión (opcional):** en la pantalla de inicio y bloqueo y en la consola de texto, con confirmación y avisos de recuperación; nunca se activa solo.
- **Endurecimiento opcional** en la app de escritorio: sudo y las ventanas de administrador sin recordar la autorización, quitar un móvil solo con administrador, y activar o desactivar las actualizaciones automáticas.
- Avisos en el PC: parche de seguridad del móvil muy antiguo y atestación revocada por Google después de vincular; estado de la app de cada móvil (al día, disponible, necesaria).
- Compatibilidad entre versiones: el PC ignora los mensajes que no conoce y admite el protocolo anterior; un paquete puede exigir una versión mínima de la app.

## v0.3.3

**Mejoras**
- **La app del móvil reconecta mucho antes con el PC.** Medido con un Pixel 10 y un Samsung A7 tras un corte de 100 s del PC:
  - **Abrir la app** o **encender la pantalla**: reconecta al instante (menos de 1 s). Antes, abrir la app no aceleraba nada y tardaba casi 1 min.
  - **Con la app a la vista:** unos 11 s (antes 56 s).
  - **En segundo plano sin tocar el móvil:** unos 52 s; el tope es de 60 s para no gastar batería.
  - Los PC ya conectados no se tocan.
- **App de escritorio:** nueva paleta de color «gris cálido», con menos contraste que la berenjena anterior y el naranja como único color.
- **Resumen:** la tarjeta «Sitios con móvil activado» dice cuáles son los sitios (por ejemplo «inicio y bloqueo, sudo») y es un botón que abre «Dónde se usa».

## v0.3.2

**Correcciones de seguridad y estabilidad** (salen de revisar línea a línea el módulo PAM, `mobilelogin-gdm` y el servicio)
- **Módulo PAM:** `connect()` con plazo (un servicio colgado ya no bloquea la petición de contraseña), sin `SIGPIPE` que mate al programa, y un `mode=` mal escrito ya no se trata como `wait` (podía aprobar en vez del token); borrado seguro del token y comparación de nombres sin depender del idioma.
- **`mobilelogin-gdm`:** los ficheros de `/etc/pam.d` se escriben de forma atómica y comprobada. Antes, un fallo a mitad podía dejar `sudo` o `sshd` vacíos y el guion terminaba «con éxito». Respeta enlaces simbólicos y comentarios del administrador, y no deja copias `.orig` sobrantes.
- **Servicio:** los fallos sin autenticar se anotan como mucho 20 por minuto (una avalancha desde la red llenaba el disco y desplazaba el historial); el código de emparejamiento se comprueba antes de la atestación; la atestación exige que la clave se generara en el móvil y rechaza claves que admiten PIN; una solicitud vencida ya no se puede revivir atrasando el reloj del PC; el servicio corre sin capacidades de root.
- **Reloj desfasado:** si el reloj del PC no coincidía con el del móvil, el móvil descartaba las peticiones sin avisar. Ahora el PC envía los segundos que quedan y el móvil los cuenta con su reloj (máximo 5 min).
- **Archivos del programa** en paquetes `.rpm`: usa `rpm -V`, y los archivos borrados cuentan como modificados.

**App de escritorio rediseñada:** menú lateral con siete páginas (Resumen, Móviles, Dónde se usa, Redes de confianza, Actividad, Servicio y actualizaciones, App para Android), tema Ubuntu y el icono real arriba a la izquierda. Avisa si el reloj del equipo no está sincronizado.

**Pruebas:** matriz de PAM con móvil simulado, pruebas dinámicas del red team y pruebas con un Pixel 10 real (aprobar con la huella, rechazar y caducar).

## v0.3.1

**Novedades**
- **«Contraseña y móvil» (opcional)** en `sudo`, las ventanas de administrador y SSH: además de la contraseña hace falta aprobar en el móvil. La pantalla de inicio y la consola nunca lo exigen, para poder recuperar el equipo.
- **Redes de confianza:** el PC solo atiende al móvil en las redes que elijas.
- **Al vincular, se consulta la revocación de Google** (con la última lista guardada si no hay Internet).
- **Otras distribuciones y servidores:** paquete `.rpm`, instalador y actualizador para apt, dnf y zypper, firewalld, política SELinux propia para Fedora/RHEL y ficheros PAM fuera de `/etc/pam.d` (openSUSE).
- Pilas PAM de tipo Red Hat en modo estricto.

**Pruebas:** matriz de 75 pruebas adversariales (`docs/red-team.md`) y `scripts/red-team.sh`.

## v0.3.0

**Novedades**
- **Menú propio para cada PC en la app del móvil**, con su actividad, acciones con huella (bloquear, cerrar sesión, reiniciar, apagar, quitar) y estado de conexión en tiempo real.
- **PC:** burbuja en el icono con el número de móviles vinculados e integridad de los archivos del programa.
- Las acciones desde el móvil dicen la verdad: «quitar» siempre llega y «bloquear» avisa si no hay sesión que bloquear.

**Seguridad**
- La firma oficial de la app es obligatoria al vincular; ruta de certificados X.509 y DER estrictos en la atestación.
- La actualización de la app exige los trozos en orden exacto.
- Los códigos de vinculación solo se aceptan escaneados dentro de la app; defensas de interfaz contra superposiciones.
- El cortafuegos solo abre el puerto a la red local.
- El instalador descarga todo de la misma versión.
- Dependencias al día (p256 0.14, rusqlite 0.44, rcgen 0.14, sha2 0.11, qrcode 0.15).

## v0.2.8

- **Versiones firmadas:** cada versión lleva `SHA256SUMS.sig` (firma Ed25519 con una clave que no está en GitHub). El actualizador de los PC y el instalador solo instalan si la firma es válida, así que una cuenta de GitHub comprometida ya no basta para instalar código como root.
- Arreglos de la revisión de seguridad.
- App: el aviso de que una VPN impide llegar al PC se ve en la notificación aunque haya varios PC.

## v0.2.7

- **La app ya no se cierra** cuando el PC no responde o no hay red (la búsqueda mDNS se cerraba en bucle en Android 14 y posteriores).
- Correcciones de seguridad de la auditoría complementaria (ML-02, 05, 16, 17 y 18).

## v0.2.6

- **Aprobar con el móvil también `sudo` y las ventanas de administrador**, además de la pantalla de inicio y de bloqueo.

## v0.2.5

- Versión de prueba de la actualización automática (sin cambios para el usuario).

## v0.2.4

- **Arreglo del actualizador automático del PC**, que no llegaba a instalar la versión nueva.

## v0.2.3

- Versión de prueba de la actualización automática (sin cambios para el usuario). Restaura las versiones de las dependencias del `Cargo.lock`.

## v0.2.2

- **Actualizaciones automáticas:** el PC busca versiones nuevas y las instala solo, y la app del móvil se actualiza en silencio con la que trae el PC.

## v0.2.1

- Correcciones de la auditoría de seguridad y de estabilidad.
- App de escritorio: botón **Arrancar** cuando el servicio está detenido.

## v0.2.0

- Icono propio de MobileLogin.
- **La app del móvil se actualiza desde el PC.**
- Menos consumo de batería en el móvil.

## v0.1.0

- Primera versión: **inicio de sesión en Linux (Ubuntu, GNOME) aprobado con la huella en Android.**
