# Medidas de reconexión con un móvil real (Samsung A7, Android 10, 2026-12-24)

Idea 5 de la hoja de ruta («detección inmediata del PC por el móvil»), punto 3.1. Se midió con la app de depuración
(`org.mobilelogin.app.debug`, instalada **al lado** de la oficial, que no se tocó), por USB, contra un `mobilelogind` de pruebas en
el PC (`--allow-unattested`, puerto 47299) con su anuncio mDNS, wifi de casa, **pantalla apagada** (segundo plano).
Herramienta: `scripts/emulador/medir-reconexion.py`; los intentos del móvil se ven con `adb logcat -s MobileLogin`.

## Lo que se encontró

1. **Cada intento fallido costaba unos 6 s de más.** Cuando el servicio del PC está caído, la conexión es rechazada
   (`ECONNREFUSED`): el PC está ahí, la dirección es buena. Pero `open()` lanzaba una búsqueda mDNS de 6 s antes de rendirse. Con
   esperas de 2, 4, 8, 16, 32, 60 s eso alargaba la recuperación.
2. **El doble de espera en cada fallo es demasiado lento al principio.** Si el servicio vuelve un instante después de un intento,
   el siguiente era a +4 s, luego +8, +16… Se midió 126 s y 46,7 s en caídas de 1,7 s.
3. **Tras un rato largo en reposo (≥ 3 min, pantalla apagada) el móvil tarda en enterarse de que el PC se reinició**: 20–85 s en
   varias medidas, aunque su calendario de reintentos sea corto. No es del programa: es el ahorro de energía de la wifi del A7
   (los paquetes, incluido el cierre de la conexión, se entregan con retraso). Con un `WifiLock` de alto rendimiento se evitaría,
   a costa de batería; **no se ha hecho**.

## Cambios en la app (compilados y medidos en el A7)

- Si la conexión es rechazada, **no se busca por mDNS** (la dirección es buena): el intento cuesta ~25 ms.
- Esperas entre intentos: 2, 3, 4, 6, 8, 12, 18, 27, 40 y 60 s (antes 2, 4, 8, 16, 32, 60).

## Resultados

Servicio del PC caído y vuelto a levantar; segundos desde que acepta conexiones hasta que el móvil vuelve a estar conectado.

| Caída del PC | Antes | Después |
| --- | --- | --- |
| 1,5 s | 1,2 | 0,8 – 19,5 (varía con el reposo, ver arriba) |
| 1,7 s | 46,7 | 0,8 |
| 1,9 s | 1,2 | 0,8 |
| 2,1 s | 10,6 | 0,4 |
| 2,4 s | 0,4 | 0,4 |
| 3 s | — | 2,8 |
| 5 s | 7,7 | 0,8 |
| 10 s | — | 5,7 |
| 20 s | 6,5 | 4,1 |
| 45 s | 13,8 | 9,0 – 19,5 |

Wifi del móvil apagada 5 s y encendida: **nueva conexión registrada a los 4,2–4,4 s** de encender la wifi (incluye unos 3 s de la
propia wifi). Sin cambios en esto.

**Límites de la medida:** un solo móvil, una sola red, pocas repeticiones por caso; el servicio de pruebas se reinicia a mano y su
anuncio mDNS no se renueva como lo haría el servicio real (en el PC real `mobilelogin-mdns` se reinicia con el servicio).
No se midieron los escenarios con datos móviles, VPN, suspensión del PC ni cambio de IP.

## Descubrimiento del PC sin avahi (responder mDNS propio)

`packaging/mobilelogin-mdns` responde ahora por sí mismo cuando no hay avahi (`--sin-avahi` lo fuerza). Prueba con el A7 real, wifi de
casa, avahi **sin** anunciar este servicio (solo el responder propio):

| Situación | Resultado |
| --- | --- |
| Dirección guardada en el móvil: `192.168.1.250` (nadie contesta), con el responder | Conectó a los **2,6 s** y corrigió la dirección guardada a `192.168.1.106` |
| La misma, **sin** el responder (control) | No conectó en 25 s; la dirección siguió mal |

Los paquetes se comprueban sin red con `scripts/prueba-mdns.py` (16 comprobaciones, también en la CI). Falta probar la renovación al cambiar
de IP del PC y la cesión a avahi cuando aparece.
