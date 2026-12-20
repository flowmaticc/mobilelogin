# Auditoría de seguridad y estabilidad — v0.2.1

Fecha: 2026-12-20. Alcance: servicio del PC (`mobilelogind`), módulo PAM, ayudantes (`mobilelogin-gdm`, `mobilelogin-mdns`, `mobilelogin-credentials`), app de escritorio, app de Android, empaquetado y publicación.

## Pruebas de robustez realizadas

Contra el servicio instalado en una máquina virtual, desde la red y como usuario local sin privilegios:

| Prueba | Resultado en 0.2.0 | Tras las correcciones |
| --- | --- | --- |
| Datos aleatorios sin TLS | Rechazados, servicio estable | Igual |
| JSON inválido por TLS | Conexión cerrada, servicio estable | Igual |
| Línea de 1 MB | Conexión cortada (límite 64 KB), servicio estable | Igual |
| Inicio de sesión con dispositivo falso | «dispositivo desconocido» | Igual |
| 800 conexiones abiertas a la vez | Servicio estable, 18 MB de memoria | Igual |
| 400 conexiones al socket de control | Servicio estable | Igual |
| 1.500 conexiones (por encima del límite de descriptores) | **Fallo:** el bucle de aceptación giraba sin pausa y escribió ~36.000 líneas de registro en segundos | Corregido (ver abajo) |
| Pruebas de extremo a extremo (12) | Correctas | Correctas |

## Hallazgos y correcciones

| # | Gravedad | Hallazgo | Corrección |
| --- | --- | --- | --- |
| 1 | Media | Con los descriptores agotados, el bucle de aceptación giraba al 100 % y llenaba el registro (DoS desde la red local) | Límite de conexiones simultáneas (128 móviles, 256 de control), pausa de 200 ms ante errores de aceptación, registro limitado a 30 mensajes por minuto y `LimitNOFILE=4096` |
| 2 | Media | La atestación comprobaba el nombre del paquete de la app, pero no su firma: una app falsa con el mismo nombre en un móvil auténtico podía vincularse | Las versiones publicadas incluyen en el paquete del PC la huella del certificado de firma de la APK; el PC rechaza al vincular apps firmadas con otra clave |
| 3 | Media | El `versionCode` de la app salía del contador de ejecuciones de GitHub: si se reiniciaba, las actualizaciones dejarían de instalarse | `versionCode` derivado de la versión (1.2.3 → 10203) |
| 4 | Baja | Las tablas de solicitudes, tokens y auditoría crecían sin límite | Limpieza cada 6 horas (solicitudes y tokens de más de 30 días, auditoría de más de un año o por encima de 50.000 entradas) |
| 5 | Baja | Los nombres de usuario solo se buscaban en `/etc/passwd` (fallaba con LDAP/SSSD) | Búsqueda por NSS (`getpwnam_r` / `getpwuid_r`) |
| 6 | Baja | Un nombre de dispositivo con caracteres de control o marcado (`<b>`, `&`) podía alterar la app de escritorio | Se rechazan caracteres de control y se escapa el texto en la interfaz |
| 7 | Baja | Una descarga de actualización mayor de lo anunciado se seguía escribiendo | Se cancela si supera el tamaño anunciado (o 200 MB) |
| 8 | Estabilidad | Con el servicio detenido, la app de escritorio solo lo indicaba | Botón «Arrancar» (pide la contraseña de administrador) que además explica la causa, por ejemplo un puerto ocupado |

## Revisado sin hallazgos

- **Autorización:** cada aprobación es una firma ECDSA P-256 de un desafío de un solo uso, ligado al equipo, al usuario, al servicio y a la hora, con una clave que exige biometría en cada uso. El PC reconstruye el mensaje firmado desde su base de datos, la transición `pending → approved → consumed` es atómica y una firma repetida, caducada o de otra solicitud se rechaza (pruebas 3 y 7 de `prueba-fase1.sh`).
- **Socket de control (`0666`):** los permisos se deciden por el uid del que llama (`SO_PEERCRED`). Un usuario normal solo ve y quita sus propios móviles. Pedir autenticaciones, avisos y canjes de tokens es solo para root. Un usuario no puede canjear un token aunque lo capture.
- **Tokens de GNOME:** son de un solo uso, caducan a los 30 s y se envían por D-Bus solo a procesos `gnome-shell` del usuario que aprobó o de la pantalla de inicio. Solo el módulo PAM, como root, puede canjearlos.
- **PAM:** el módulo nunca bloquea la pila. Si el servicio falla, no hay móvil o se agota el tiempo, sigue la contraseña. Usuario y servicio se validan antes de construir el JSON.
- **Canal:** TLS 1.3 con certificado fijado en el QR. Sin TLS el servicio no responde.
- **Actualizaciones de la app:** la APK llega desde el PC por el canal verificado, el móvil comprueba su SHA-256 y Android exige la misma firma que la app instalada.
- **Instalación y desinstalación:** `apt remove` deja `gdm-password` byte a byte como estaba (probado). `apt purge` borra los datos.

## Riesgos que se mantienen (documentados)

- **Fatiga de aprobación:** alguien frente al PC puede insistir en pedir accesos. Lo mitigan el código de 6 cifras visible en ambas pantallas y que los avisos repetidos se agrupan durante 20 s.
- **Root en el PC** puede saltarse PAM, como con cualquier método de inicio de sesión.
- **Revocación de atestaciones:** no se consulta la lista de Google, porque requiere Internet.
- **Cortafuegos:** si `ufw` está activo, el puerto 47200 se abre para cualquier red a la que se conecte el equipo. El servicio exige TLS y autenticación, pero en redes públicas conviene desactivar el login con el móvil o limitar el puerto a la red de casa.
- **Instalador:** comprueba la SHA-256 del paquete publicado contra el `SHA256SUMS` de la misma publicación. Protege frente a descargas corruptas, no frente a una cuenta de GitHub comprometida. Pendiente: firmar las publicaciones con GPG o un repositorio APT firmado.
- **Nombre D-Bus:** el ayudante ocupa `org.ovirt.vdsm.Credentials`, el gestor de credenciales que escucha GNOME. En máquinas virtuales oVirt con su agente instalado habría conflicto; el ayudante lo detecta y no arranca.
- **Llavero de GNOME:** al entrar con el móvil queda bloqueado hasta que se usa la contraseña.
