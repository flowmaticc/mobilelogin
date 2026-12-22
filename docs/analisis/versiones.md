# Versiones distintas en el PC y en el móvil

Análisis por lectura del código (0.3.3). No se ha probado ni se ha cambiado código.

## Qué pasa hoy

- Hay un número de protocolo (`PROTOCOL_VERSION = 1`, ALPN `mobilelogin/1`). El PC lo comprueba
  al **vincular** y el móvil al leer el QR. Al **conectar** no se comprueba.
- El móvil dice su versión al conectar. Si es más antigua que la APK que trae el PC, el PC se la
  ofrece. **No hay versión mínima ni actualización obligatoria.**
- Un móvil antiguo ignora los mensajes que no conoce. Un móvil más nuevo que envíe algo que el
  PC no conoce hace que el PC cierre la conexión.
- La APK se envía **por la conexión ya iniciada**. Si una versión rompe la conexión, el móvil no
  puede actualizarse desde el PC. Queda descargarla de GitHub (QR de «App para Android»), que
  necesita Internet. Instalada encima conserva la vinculación, si la firma es la misma.
- Android no permite volver a una versión anterior sin desinstalar, y desinstalar borra las
  claves: un fallo en la app se corrige publicando una versión nueva.

## Propuesta

1. **Separar versión de la app y versión del protocolo.** Solo el protocolo decide si se
   entienden; un número de app distinto no bloquea nada.
2. **Compatibilidad con la versión anterior.** El PC admite el protocolo N y N-1, porque se
   actualiza antes que el móvil.
3. **Canal de actualización que no cambia.** Conectar, identificarse y descargar la APK forman un
   núcleo estable en todas las versiones. Es lo que impide quedarse sin forma de actualizar.
   Debe probarse antes de publicar: móvil de la versión anterior contra PC nuevo.
4. **Tres estados**

| Estado | Cuándo | Qué ocurre |
| --- | --- | --- |
| Al día | Misma versión o compatible | Nada |
| Actualización disponible | Hay una más nueva | Aviso; todo funciona |
| Actualización necesaria | Protocolo ya no admitido, o fallo de seguridad grave | El móvil no aprueba, pero **sí puede actualizarse** |

5. **La versión mínima viene en el paquete firmado del PC**, no de un servidor.
6. **No bloquear sin salida.** Con «Contraseña y móvil» activo, un móvil bloqueado deja sin
   `sudo`. El PC debe avisar antes de actualizar, dar un plazo y permitir que el administrador
   decida seguir aceptando la versión anterior, sabiendo el riesgo. La contraseña sigue
   funcionando en los sitios que no están en modo estricto.
7. **Móvil más nuevo que el PC:** avisar de que hay que actualizar el PC, sin cerrar la conexión
   por un mensaje desconocido.

## Qué puede hacer la app al actualizar

La primera vez, Android pide permiso y confirmación. Después puede instalar sin preguntar
(Android 12 o posterior, si la app se instaló a sí misma). Al instalar, Android cierra la app y
esta vuelve a conectar (`MY_PACKAGE_REPLACED`): no hace falta un botón de reinicio.
