# Auditoría adversarial («red team») — v0.3.1

La pregunta de fondo es: **¿puede alguien conseguir que Linux le deje entrar sin que el propietario
lo apruebe en su móvil (o sin su contraseña)?** Para responderla no se ataca la criptografía
(ECDSA, TLS 1.3), sino los bordes: las rutas de autenticación, el ciclo de vida de los móviles,
el aislamiento entre usuarios y procesos, Android, las actualizaciones y el acceso físico.

Son 75 pruebas en 7 áreas, propuestas por un revisor externo. Cada una indica cómo se comprueba:

| Marca | Significado |
| --- | --- |
| **A** | automatizada y reproducible: `scripts/red-team.sh` (RT-xx), `scripts/prueba-fase1.sh` (F-xx), `scripts/prueba-firma.sh`, tests de Rust |
| **M** | comprobada a mano, en una VM o con un móvil real; el resultado está en [auditoria.md](auditoria.md) |
| **D** | por diseño o revisión del código, sin prueba dinámica propia |
| **P** | pendiente |

`red-team.sh` se ejecuta en una VM desechable, contra el servicio instalado y un usuario local sin
privilegios. Última ejecución: 22/12/2026, Ubuntu 26.04, todo correcto.

Esto es una revisión interna, no una auditoría independiente.

## 1. PAM y pantalla de inicio (15)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 1 | Sin móvil conectado, sudo/polkit/GDM/login piden la contraseña | Se llega a la contraseña | M (matriz PAM en VM) |
| 2 | Servicio parado: la contraseña funciona | Se llega a la contraseña | M (Ubuntu, Debian, Fedora, openSUSE) |
| 3 | Contraseña incorrecta + móvil que aprueba, en modo estricto | No entra | M (VM, usuario de prueba) |
| 4 | Contraseña correcta + móvil que rechaza o no responde, en modo estricto | No entra | M (Ubuntu, Debian, Fedora, openSUSE; SSH real) |
| 5 | Modo estricto en pilas de tipo Red Hat (`sufficient pam_unix` dentro de un `include`) | El móvil se evalúa igualmente (`substack`) | M (Fedora: fallo encontrado y corregido) |
| 6 | La pantalla de inicio y la consola nunca exigen el móvil | `strict gdm` se niega; login no se toca | D + M |
| 7 | Servicio falso de un usuario normal en `/run/mobilelogin/ctl.sock` | PAM lo ignora («no es de root») | A (RT-13) |
| 8 | Desactivar un sitio o desinstalar | Ficheros PAM idénticos a los originales (md5) | M (las cuatro distros) |
| 9 | Ficheros PAM fuera de `/etc/pam.d` (openSUSE, polkit en Ubuntu) | Copia marcada en `/etc`, que se borra al desactivar | M (openSUSE) |
| 10 | `sudo -i` que solo delega en `sudo` | No se toca (hereda) | M (Fedora) |
| 11 | El módulo solo pregunta por el usuario de PAM, validado | Nombre validado igual en el módulo y en el servicio | D (F-8: el móvil no aprueba a otro usuario) |
| 12 | Token de GNOME canjeado en la pantalla de bloqueo de OTRO usuario | Rechazado (el usuario debe coincidir) | A (`scripts/prueba-red-team-dinamica.sh`: token de otro usuario, reutilizado, inventado y caducado) |
| 13 | Aprobación con contraseña escrita a la vez (GDM en paralelo) | Gana lo primero y la solicitud se cancela | M (Pixel, 0.2.x) |
| 14 | Otros módulos PAM ajenos que devuelvan `PAM_IGNORE` (p. ej. pam_pkcs11) | MobileLogin no convierte un fallo en éxito | D (`required`/`[success=done default=ignore]`) |
| 15 | SELinux: sshd, pantalla de inicio y polkit pueden hablar con el servicio, y nadie más gana permisos | Política propia `mobilelogind_t` | M (Fedora 45, openSUSE) |

## 2. Vinculación y revocación (12)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 16 | Reutilizar un QR ya usado | Rechazado | A (F-1) |
| 17 | QR caducado (5 min) | Rechazado | A (`scripts/prueba-red-team-dinamica.sh`) |
| 18 | Un usuario normal crea un código de vinculación | Denegado (solo root) | A (RT-06) |
| 19 | Vincular con una app de otra firma | Rechazado | M (Galaxy A7 real) + A (tests) |
| 20 | Vincular sin conocer la firma oficial (falta `apk.json`) | Rechazado | A (F-13) |
| 21 | Vincular sin atestación de hardware | Rechazado | A (F-12) |
| 22 | Móvil con bootloader desbloqueado o arranque no verificado | Rechazado | A (tests con descripciones sintéticas) |
| 23 | Certificado de atestación revocado por Google | Rechazado (si hay lista) | A (tests) |
| 24 | Móvil revocado intenta conectar o aprobar | Rechazado; su conexión se corta | A (F-9) |
| 25 | Quitar un móvil desde el propio móvil (con huella) | Revocado en el PC y en el móvil | M (A7 real; fallo de respuesta perdida corregido) |
| 26 | Un usuario quita el móvil de otro | Denegado | A (RT-08) |
| 27 | Reinstalar la app o perder el móvil | Claves nuevas; el viejo se quita desde el PC | A (`scripts/prueba-red-team-dinamica.sh`: el móvil revocado desde el PC ya no aprueba) |

## 3. Protocolo y criptografía (12)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 28 | Repetir una aprobación capturada | Rechazada | A (F-3) |
| 29 | Firma antigua aplicada a una solicitud nueva | Rechazada | A (F-7, RT-19) |
| 30 | Solicitudes simultáneas de dos usuarios | El móvil solo aprueba la de su usuario | A (RT-18) |
| 31 | Caducidad de la solicitud | No da acceso | A (F-6) |
| 32 | Acción (bloquear, reiniciar…) firmada con la clave sin huella | Rechazada | A (F-8b) |
| 33 | Repetir la firma de una acción | Rechazada | A (F-8b) |
| 34 | PC impostor con otro certificado | El móvil no habla con él | A (F-10) |
| 35 | Cliente sin TLS | Sin respuesta legible | A (F-11) |
| 36 | Mensajes enormes o a medias del PC al móvil | Cortados (64 KiB, 30 s) | M (A7 contra PC falso) |
| 37 | Mensajes malformados al socket de control | El servicio sigue vivo | A (RT-12) |
| 38 | DER de atestación malformado o ambiguo | Rechazado sin pánico | A (tests: DER estricto + 50 000 mutaciones + 30 cadenas reales) |
| 39 | Anuncios mDNS falsos | Solo descubren; el certificado fijado decide | D + A (F-10) |

## 4. D-Bus y aislamiento entre usuarios (10)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 40 | Usuario normal pide una autenticación | Denegado | A (RT-01) |
| 41 | Usuario normal envía avisos | Denegado | A (RT-02) |
| 42 | Usuario normal canjea un token | Denegado | A (RT-03) |
| 43 | Usuario normal cancela solicitudes ajenas | Denegado | A (RT-04) |
| 44 | Usuario normal se suscribe a los tokens | Denegado | A (RT-05) |
| 45 | Token reutilizado | Rechazado | A (RT-15) |
| 46 | Token inventado | Rechazado | A (RT-16) |
| 47 | Token caducado (30 s) | Rechazado | A (RT-17) |
| 48 | Un proceso que no es gnome-shell recibe el token por D-Bus | El ayudante solo lo entrega a gnome-shell del usuario | D (`mobilelogin-credentials`) · P dinámica |
| 49 | Un usuario ve móviles o actividad de otros | No ve nada ajeno | A (RT-09) |

## 5. Android y atestación (10)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 50 | La clave de autorización exige huella en cada firma | Atestación lo comprueba | A (tests) + M (Pixel, A7) |
| 51 | La clave privada no sale del Keystore | No exportable (atestación TEE/StrongBox) | D |
| 52 | App modificada o con otra firma | Rechazada al vincular | M (A7) |
| 53 | Instalar una APK antigua encima | Android lo impide (versionCode) | D |
| 54 | Actualización de la app con trozos desordenados, repetidos o de más | Descartada | D (código) · P dinámica |
| 55 | Códigos de vinculación por enlace, otra app o adb | Ignorados en la app publicada | M (A7: QR inyectado ignorado; manifiesto de la release sin enlace) |
| 56 | Pantallas internas abiertas desde fuera | No exportadas | M (A7: adb no puede abrirlas) |
| 57 | Toques bajo una ventana superpuesta | Ignorados | D (`filterTouchesWhenObscured`) |
| 58 | Depuración USB activa | Aviso en la app | M (A7) |
| 59 | Fallos del TEE o de la biometría del fabricante | Fuera del alcance de la app | D (riesgo residual documentado) |

## 6. Actualizaciones y cadena de suministro (8)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 60 | Paquete modificado después de firmar | Rechazado | A (prueba-firma) |
| 61 | Firma ausente, inválida o de otra clave | Rechazado | A (prueba-firma) |
| 62 | SHA256SUMS alterado | Rechazado | A (prueba-firma) |
| 63 | Mezcla de ficheros de dos versiones (caché de GitHub) | Rechazado; el instalador descarga todo de la misma versión | M |
| 64 | Paquete .deb/.rpm de otra versión | Rechazado | A (CI: `--verify`) |
| 65 | Dependencias con avisos de seguridad | El CI falla | A (`cargo audit`) |
| 66 | Acciones de GitHub sin fijar o permisos de escritura de más | El CI falla | A (trabajo «Acciones fijadas por SHA») |
| 67 | Código malicioso antes de firmar (cuenta o dependencia comprometidas) | Mitigado, no evitado | D (riesgo residual) |

## 7. Recuperación y acceso físico (8)

| # | Prueba | Resultado esperado | Cómo |
| --- | --- | --- | --- |
| 68 | Perder el móvil con modo estricto activo | Recuperación por consola o modo de recuperación | A (`scripts/prueba-pam.sh`: en estricto, sin móvil o sin servicio no se entra) + D (recuperación por consola, [modo-estricto.md](modo-estricto.md)) |
| 69 | Cambiar el modo de un sitio sin ser administrador | Denegado | D (pkexec/root) |
| 70 | Agotar el socket con conexiones ociosas | root (PAM) sigue atendido | A (RT-11) |
| 71 | Leer la base de datos o modificar el programa como usuario | Denegado | A (RT-10) |
| 72 | Root modifica el programa | No se puede impedir; la app del PC lo detecta | D (riesgo residual) |
| 73 | Móvil fuera de las redes de confianza | No atendido | A (F-8c) |
| 74 | Cortafuegos: solo red local, sin tocar reglas ajenas | Correcto | M (ufw en Ubuntu, firewalld en Fedora) |
| 75 | Reinicio del PC con el móvil vinculado | El móvil se reconecta solo | M (A7: 10 s) |

## Resumen

| | Número |
| --- | --- |
| Automatizadas (A) | 44 |
| Comprobadas a mano (M, sin A) | 20 |
| Por diseño o código (D, sin A ni M) | 15 |
| Con una parte dinámica pendiente (P) | 2 |

Pendientes de prueba dinámica: entrega del token solo a gnome-shell (48; necesita una sesión de GNOME con D-Bus) y actualización de la app con trozos alterados (54; el control está en la app Android y necesita un móvil o emulador). Ninguna tiene un fallo conocido: falta demostrarlas con una prueba reproducible. Las pruebas 12, 17, 27 y 68 se demostraron el 2026-12-22 (Ubuntu 26.04, móvil simulado).