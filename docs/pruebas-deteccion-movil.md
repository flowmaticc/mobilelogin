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

## Sin medir todavía

Descubrimiento real por mDNS en una wifi con el PC en la misma red; móvil con la pantalla apagada
(Doze); reinicio del móvil (¿arranca el servicio solo?); aprobación de accesos con huella.
