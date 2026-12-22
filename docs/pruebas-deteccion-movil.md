# Pruebas de detección y reconexión del móvil

Fecha: 2026-12-22. Móvil: Pixel 10 (Android 17), app 0.3.1, conectado por USB a la VM Ubuntu 26.04.
El camino es `adb reverse` + túnel SSH, **sin mDNS** (la VM está en red NAT). Mide el
comportamiento de reconexión de la app y del servicio, no el descubrimiento por mDNS.
Tiempo = hasta que el servicio ve al móvil «conectado» (sondeo cada 0,2 s).

| # | Escenario | Resultado |
| --- | --- | --- |
| S1 | Se reinicia el servicio del PC con la app abierta | Vuelve en **2,3–2,9 s** (3 intentos) |
| S2 | El PC no es alcanzable 15 s y vuelve | Reconecta **12 s** después de volver |
| S2 | Ídem 60 s | Reconecta **28 s** después |
| S3 | Wifi apagado | **Se desconecta** aunque haya otro camino (el USB); la app espera al wifi |
| S3 | Wifi encendido de nuevo (10, 60 y 120 s apagado) | Conectado a los **2,5–3,1 s** |
| S3 | Datos móviles apagados / modo avión | Sin efecto (sigue conectado; el avión no apagó el wifi) |
| S4 | App en segundo plano 60 s | Sigue conectada |
| S4 | App cerrada a la fuerza | El PC lo nota al instante; **no se reconecta sola** (45 s) |
| S4 | Abrir la app tras cerrarla | Conectada en menos de 1 s |
| S5 | PC fuera 100 s, sin tocar el móvil | Reconecta **61 s** después de volver |
| S5 | PC fuera 100 s y **abrir la app** al volver | **60 s**: abrir la app no acelera nada |

## Repetición con la app 0.3.2 (publicada el mismo día)

Misma serie, mismo Pixel y mismo camino USB, con la app 0.3.2 instalada desde el borrador de la versión.
La 0.3.2 cambia cómo se cuenta el plazo de las peticiones, **no** el reintento de la conexión: se esperaba
el mismo comportamiento y es lo que salió.

| Escenario | 0.3.1 | 0.3.2 |
| --- | --- | --- |
| Reinicio del servicio con la app abierta | 2,3–2,9 s | 2,2–2,4 s |
| Wifi apagado | se desconecta | se desconecta |
| Wifi encendido de nuevo | 2,5–3,1 s | 2,8–3,5 s |
| Datos móviles / modo avión | sin efecto | sin efecto |
| PC fuera 15 s | 12 s | 11,1 s |
| PC fuera 60 s | 28 s | 26,3 s |
| PC fuera 100 s, sin tocar el móvil | 61 s | 56,2 s |
| PC fuera 100 s y abrir la app | 60 s | 55,9 s |
| App en segundo plano 60 s | sigue conectada | sigue conectada |
| App cerrada a la fuerza | no reconecta sola | no reconecta sola |
| Abrir la app tras cerrarla | < 1 s | 0,2 s |

Conclusión: sigue pendiente la mejora principal (reintentar al abrir la app y limitar la espera con la app
en primer plano). Con la 0.3.2, tras un corte del PC de 100 s el móvil tarda casi un minuto en volver aunque
el usuario abra la app.

## Qué dice el código (`LinkService.kt`)

- Con wifi, tras un fallo la espera empieza en **2 s y se duplica hasta 5 min** (2, 4, 8, 16, 32, 64…).
  Los 12, 28 y 61 s de arriba salen de ahí.
- Solo la acorta el vigía mDNS (`updateWatcher`): si el PC se anuncia, se reintenta al momento.
  Si el PC vuelve sin anunciarse de nuevo (misma IP tras suspender, red que parpadea), se espera
  el siguiente intento, de hasta 5 min.
- Sin wifi no se hace nada («En espera de Wi-Fi»); al volver el wifi se reintenta al instante
  (por eso S3 da 2,5–3 s: es lo que tarda el wifi en asociarse).
- Abrir la app **no** fuerza un reintento.

## Mejoras propuestas (idea 5 de la hoja de ruta)

1. Al abrir la app (o al volver a primer plano), reiniciar la espera y reintentar ya.
2. Con la app en primer plano, tope de espera bajo (5–10 s) en vez de 5 min.
3. Con la app en segundo plano, tope de 60 s mientras haya wifi (el coste de un intento fallido es mínimo).
4. Reintentar también cuando cambia la red (ya hecho con el wifi) y cuando el sistema avisa de que
   la pantalla se enciende o se desbloquea.
5. Que el PC se anuncie por mDNS al reanudar de suspensión y al cambiar de red.

## Aprobaciones con el móvil real (huella)

Petición `mobilelogin-ctl test` desde la VM, respondida en el Pixel:

| Prueba | Resultado |
| --- | --- |
| Aprobar con la huella | `Approved: aprobada con la huella en el móvil` |
| Rechazar en el móvil | `Denied: rechazada en el móvil` |
| Sin respuesta (10 s) | `Expired: nadie respondió a tiempo` |
| Del envío al aviso en el móvil (5 repeticiones) | 0,6–1,4 s |

## Hallazgo: un reloj del PC desfasado hace que el móvil ignore las peticiones

La primera vez no llegó ninguna petición al móvil. Causa: el reloj de la VM iba **19 h por detrás**
del móvil (sin sincronizar). En `LinkService.onRequest`, la app calcula `left = expiresAt - ahora_del_móvil`
y, si es ≤ 0, descarta la petición («Solicitud ignorada: ya había caducado»). Con el reloj del PC
adelantado o atrasado más allá del plazo, **el móvil nunca muestra el aviso** y el usuario solo ve
que «no pasa nada» hasta que cae a la contraseña.

Con la VM en hora (`date -s`) las tres pruebas funcionaron. Corrección aplicada el mismo día (ver más abajo; la parte Android la compila la CI, sin probar aún en el móvil). Propuesta original: calcular el tiempo que queda con la duración que manda el PC
(`expiresAt - createdAt`, ya vienen en el desafío) y el reloj local del móvil, no con la hora
absoluta del PC; y, si aun así llega una petición descartada, mostrar el motivo («el reloj del PC
está desfasado») en la actividad del móvil.

## Sin medir todavía

Descubrimiento real por mDNS en una wifi con el PC en la misma red; móvil con la pantalla apagada
(Doze); reinicio del móvil (¿arranca el servicio solo?).

## ¿Debe coincidir la hora del PC y la del móvil? Análisis y cambios (2026-12-22)

**No es un requisito de seguridad, y exigirlo sería peor.** Los plazos de seguridad los fija y comprueba
solo el PC con su reloj. La aprobación firmada se pasa de pendiente a aprobada una sola vez
(`decide`, atómico) y la petición lleva un nonce único: no hay anti-repetición basada en el tiempo.
El móvil acepta el certificado por su huella fijada, sin mirar fechas, y la atestación tampoco usa
fechas (decisión documentada). Si el acceso exigiera relojes iguales, bastaría desajustar el del PC
(p. ej. un NTP falso en la red) para dejar sin servicio al móvil.

Lo que sí había eran dos debilidades, ya corregidas:

1. **App Android** (`LinkService`, `Notifications`, `HostActivity`, `Hub`): ya no usa la hora absoluta
   del PC. El PC envía los segundos que quedan (`expires_in`, campo nuevo y opcional del protocolo);
   el móvil los cuenta con su reloj monótono desde que llegan y nunca más de 5 min. Sin el campo
   (PC antiguo), usa la duración del desafío. Un PC con el reloj mal ya no hace que el móvil
   descarte las peticiones, ni puede dejar una visible más de 5 min. Al firmar una acción pedida
   desde el móvil se quitó la comprobación de fecha: el PC decide con su reloj.
2. **Demonio**: los plazos de solicitudes y acciones se miden también con el reloj monótono
   (`Deadlines`), solo para acortar. Prueba `scripts/prueba-reloj.sh`: una solicitud de 10 s,
   vencida, se aprobaba tras atrasar el reloj del PC 1 h (demonio anterior) y ahora no
   (demonio nuevo). Tokens y códigos de emparejamiento siguen con el reloj de pared porque
   viven en la base de datos.
3. **App de escritorio**: el Resumen avisa «el reloj de este equipo no está sincronizado»
   (`timedatectl show -p NTPSynchronized`).

Pendiente: probar la app Android nueva en el móvil cuando la CI saque la APK.

## Acciones desde el móvil y dos móviles a la vez (app 0.3.2, 2026-12-22)

Servicio de la VM en modo `--simulate-actions` (las acciones se validan y se registran, **no se ejecutan**:
el registro dice «acción … (simulada, no se ejecuta)» y la VM no se reinició). Pixel 10 y Samsung A7 (Android 10)
vinculados al mismo usuario, los dos con la app 0.3.2.

| Prueba | Resultado |
| --- | --- |
| Pixel: Bloquear, Cerrar sesión, Reiniciar, Apagar (cada una con huella) | Las cuatro solicitadas y firmadas (`action_requested` → `action_*` en 1–2 s) |
| A7: Bloquear (huella) | Firmada y registrada (el primer intento no se confirmó: huella cancelada) |
| Petición de acceso con los dos móviles conectados | «Solicitud enviada a 2 móviles»; aprobada en el Pixel |
| ¿Se retira la petición del otro móvil al aprobar en uno? | Sí: el A7 mostró la pantalla de aprobación a los 2 s y volvió al menú a los 13 s, al aprobar en el Pixel |

Esto cubre el camino que cambió la 0.3.2 al firmar una acción (sin comprobar la fecha con el reloj del móvil).

**Dato extra del A7:** tras perderse su `adb reverse` y restaurarlo, tardó unos 30 s en volver a conectar con la
app 0.3.2 (espera creciente). El PR «reintento más rápido» (tope de 5 s con la app a la vista) está pensado
justo para esto.
