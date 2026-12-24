# Auditoría de seguridad y estabilidad — v0.3.1

Revisión interna, no una auditoría externa independiente. Combina revisión del código, pruebas automáticas (CI: `cargo test`, `clippy`, `cargo audit`, `scripts/prueba-fase1.sh`, `scripts/prueba-firma.sh`) y pruebas manuales en una VM con Ubuntu 26.04 y en móviles reales (Pixel 10 con Android 17 y Samsung A7 con Android 10). La primera parte (0.2.1) es del 2026-12-20; la revisión complementaria (0.2.7–0.2.8) es del 2026-12-21.

Primera revisión: 2026-12-20, versión 0.2.1. Alcance: servicio del PC (`mobilelogind`), módulo PAM, ayudantes (`mobilelogin-gdm`, `mobilelogin-mdns`, `mobilelogin-credentials`), app de escritorio, app de Android, empaquetado y publicación.

## Pruebas de robustez realizadas

Contra el servicio instalado en una máquina virtual, desde la red y como usuario local sin privilegios:

- **Datos aleatorios sin TLS**: Rechazados, servicio estable *(Tras las correcciones: Igual)*
- **JSON inválido por TLS**: Conexión cerrada, servicio estable *(Tras las correcciones: Igual)*
- **Línea de 1 MB**: Conexión cortada (límite 64 KB), servicio estable *(Tras las correcciones: Igual)*
- **Inicio de sesión con dispositivo falso**: «dispositivo desconocido» *(Tras las correcciones: Igual)*
- **800 conexiones abiertas a la vez**: Servicio estable, 18 MB de memoria *(Tras las correcciones: Igual)*
- **400 conexiones al socket de control**: Servicio estable *(Tras las correcciones: Igual)*
- **1.500 conexiones (por encima del límite de descriptores)**: **Fallo:** el bucle de aceptación giraba sin pausa y escribió ~36.000 líneas de registro en segundos *(Tras las correcciones: Corregido (ver abajo))*
- **Pruebas de extremo a extremo (12)**: Correctas *(Tras las correcciones: Correctas)*

## Hallazgos y correcciones

- **1**: Media
  - *Hallazgo:* Con los descriptores agotados, el bucle de aceptación giraba al 100 % y llenaba el registro (DoS desde la red local)
  - *Corrección:* Límite de conexiones simultáneas (128 móviles; control: ver ML-16), pausa de 200 ms ante errores de aceptación, registro limitado a 30 mensajes por minuto y `LimitNOFILE=4096`
- **2**: Media
  - *Hallazgo:* La atestación comprobaba el nombre del paquete de la app, pero no su firma: una app falsa con el mismo nombre en un móvil auténtico podía vincularse
  - *Corrección:* Las versiones publicadas incluyen en el paquete del PC la huella del certificado de firma de la APK; el PC rechaza al vincular apps firmadas con otra clave
- **3**: Media
  - *Hallazgo:* El `versionCode` de la app salía del contador de ejecuciones de GitHub: si se reiniciaba, las actualizaciones dejarían de instalarse
  - *Corrección:* `versionCode` derivado de la versión (1.2.3 → 10203)
- **4**: Baja
  - *Hallazgo:* Las tablas de solicitudes, tokens y auditoría crecían sin límite
  - *Corrección:* Limpieza cada 6 horas (solicitudes y tokens de más de 30 días, auditoría de más de un año o por encima de 50.000 entradas)
- **5**: Baja
  - *Hallazgo:* Los nombres de usuario solo se buscaban en `/etc/passwd` (fallaba con LDAP/SSSD)
  - *Corrección:* Búsqueda por NSS (`getpwnam_r` / `getpwuid_r`)
- **6**: Baja
  - *Hallazgo:* Un nombre de dispositivo con caracteres de control o marcado (`<b>`, `&`) podía alterar la app de escritorio
  - *Corrección:* Se rechazan caracteres de control y se escapa el texto en la interfaz
- **7**: Baja
  - *Hallazgo:* Una descarga de actualización mayor de lo anunciado se seguía escribiendo
  - *Corrección:* Se cancela si supera el tamaño anunciado (o 200 MB)
- **8**: Estabilidad
  - *Hallazgo:* Con el servicio detenido, la app de escritorio solo lo indicaba
  - *Corrección:* Botón «Arrancar» (pide la contraseña de administrador) que además explica la causa, por ejemplo un puerto ocupado

## Revisión complementaria (0.2.7 y 0.2.8)

Hallazgos de dos revisiones estáticas externas (ML-xx), comprobados contra el código antes de corregir nada.

- **ML-16 / ML-04**: Media
  - *Hallazgo:* 256 conexiones al socket de control sin enviar nada bloqueaban las peticiones de root (PAM). La contraseña seguía funcionando, pero no la aprobación con el móvil.
  - *Corrección:* 5 s para la primera petición; cupo propio para root; cupo compartido con tope de 8 por usuario sin privilegios
  - *Prueba:* Reproducido en la VM: con la 0.2.6, root sin respuesta; con la 0.2.7, root atendido y las conexiones ociosas cerradas a los 5 s
- **ML-05**: Baja (había mitigación)
  - *Hallazgo:* El nombre de paquete de la atestación se buscaba como bytes sueltos
  - *Corrección:* Análisis DER de `AttestationApplicationId`: un solo paquete, nombre exacto y firma oficial
  - *Prueba:* Tests unitarios; vinculación real con el Pixel 10 aceptada
- **ML-17**: Baja
  - *Hallazgo:* La app aplicaba el límite de 64 KiB después de leer la línea entera
  - *Corrección:* Límite durante la lectura, UTF-8 estricto y 30 s de plazo hasta el latido
  - *Prueba:* A7 contra un PC falso: 200 KiB → cortado al instante; mensaje a medias → cortado a los 30 s
- **ML-18**: Baja *(Hallazgo: El QR quedaba gastado al pulsar «Cancelar»; Prueba: A7: cancelar y volver a escanear funciona)*
  - *Corrección:* Se marca como usado solo cuando el PC confirma la vinculación
- **ML-02**: Media *(Prueba: CI)*
  - *Hallazgo:* CI con `contents: write` global y acciones por etiqueta
  - *Corrección:* Solo lectura salvo el trabajo que publica; acciones fijadas por SHA, con comprobación en el CI y Dependabot
- **—**: Alta (estabilidad) *(Prueba: Pixel 10: sin cierres con un PC inalcanzable)*
  - *Hallazgo:* En Android 14+ la app se cerraba en bucle si el PC no respondía (búsqueda mDNS con un ejecutor ya cerrado)
  - *Corrección:* Seguimientos anulados al terminar y avisos tardíos descartados
- **—**: Baja (uso) *(Corrección: Aviso en la app y en la notificación; Prueba: Pixel 10)*
  - *Hallazgo:* Con una VPN en el móvil (p. ej., un bloqueador por DNS) la app no llegaba al PC y no decía por qué
- **ML-01 / ML-12**: Alta *(Prueba: `scripts/prueba-firma.sh` (14 casos))*
  - *Hallazgo:* Paquete y `SHA256SUMS` del mismo origen: una cuenta de GitHub comprometida podía instalar código como root en todos los PC
  - *Corrección:* Firma Ed25519 de `SHA256SUMS` con una clave fuera de GitHub; el actualizador y el instalador la exigen; publicación como borrador hasta firmar ([firma-actualizaciones.md](firma-actualizaciones.md))
- **ML-13**: Refuerzo
  - *Hallazgo:* El módulo PAM no comprobaba quién atendía el socket
  - *Corrección:* Exige que el servicio sea root (`SO_PEERCRED`) en la ruta del sistema
  - *Prueba:* Compila sin avisos; pruebas de extremo a extremo
- **F.3**: Baja *(Corrección: Los bloqueos se recuperan tras un pánico; Prueba: Tests)*
  - *Hallazgo:* Un pánico con un mutex tomado dejaba inservible el servicio sin cerrarlo (37 `lock().unwrap()`)
- **—**: Baja (uso)
  - *Hallazgo:* Al vincular, cualquier error decía «comprueba la Wi-Fi»; el PC cortaba a los 30 s si se tardaba en poner la huella
  - *Corrección:* Mensajes según la causa, aviso previo si no hay huella registrada y 90 s de plazo

Revisado sin cambios: consultas SQL siempre con parámetros; validación coherente de nombres de usuario en PAM y en el servicio; mDNS solo sirve para descubrir, y la identidad la da el certificado fijado (ML-15). `cargo audit` no señala ningún aviso desde que se actualizaron las dependencias (p256 0.14, rusqlite 0.44).

## Revisión de la atestación y de las actualizaciones (0.3.0)

Hallazgos de una tercera revisión estática (SEC-xxx), comprobados contra el código.

- **SEC-001**: Sin huella de firma en `apk.json`, la firma de la app no se comprobaba *(Estado: Confirmado en 0.2.8)*
  - *Corrección:* `expected_signers()` falla cerrado (también con una huella mal escrita); solo el modo de pruebas lo permite
- **SEC-002**: Solo se comprobaban las firmas de la cadena y la raíz *(Estado: Confirmado)*
  - *Corrección:* Emisores CA con `keyCertSign` y `pathLen`, y rechazo de extensiones críticas desconocidas. **No se exigen fechas**: las cadenas reales de móviles con claves de fábrica llevan la raíz de Google de 2016 e intermedios caducados el 24/05/2026, con los móviles en uso, y la clave de atestación del lote es `CA:FALSE` por diseño. Comprobado con 29 cadenas reales públicas
- **SEC-003**: Lector DER propio permisivo
  - *Estado:* Confirmado (incluido un entero de 9 bytes que se truncaba en silencio)
  - *Corrección:* DER canónico, enteros estrictos, tipos comprobados, campos repetidos y bytes sobrantes rechazados; fuzzing ligero y cadenas reales como regresión
- **SEC-004**: La app no comprobaba el desplazamiento de cada trozo de la actualización (en la revisión de 0.2.7 se dijo por error que el protocolo no tenía desplazamientos) *(Estado: Confirmado)*
  - *Corrección:* Orden exacto, sin repetidos, tamaño exacto al terminar y ningún trozo después; el SHA-256 y la firma de Android se siguen exigiendo

Revisado sin cambios: el secreto del QR tiene 256 bits, se guarda como hash, es de un solo uso y caduca; los retos de acceso se consumen con una transición atómica (`pending → approved → consumed`); la matriz de PAM (sudo, sudo -i, polkit, GDM, login) llega siempre a la contraseña sin móvil y con el servicio parado.

## Cambios de seguridad de 0.3.1

- **Contraseña sola**: Siempre bastaba
  - *Ahora:* Opcional «contraseña y móvil» en sudo, polkit y SSH ([modo-estricto.md](modo-estricto.md)); la pantalla de inicio y la consola quedan para recuperar el equipo
- **Revocación de atestaciones**: No se consultaba
  - *Ahora:* Al vincular se consulta la lista de Google; sin Internet se usa la última guardada (7 días) o se anota que no se comprobó
- **Redes públicas**: El cortafuegos admitía cualquier red local
  - *Ahora:* Opcional «redes de confianza»: fuera de ellas (identificadas por el router) el servicio no atiende al móvil
- **SELinux (Fedora, RHEL, openSUSE)**: sshd y la pantalla de inicio no podían hablar con el servicio
  - *Ahora:* Política propia: el servicio en su dominio `mobilelogind_t` (sin cargar políticas ni cambiar a permisivo) y solo sshd, xdm, login, polkit y sudo pueden conectarse
- **Pilas PAM de tipo Red Hat**
  - *Ahora:* En modo estricto, el `include` de system-auth pasa a `substack`: dentro de un include, su `sufficient pam_unix` daba el acceso por bueno sin evaluar el móvil

Probado en máquinas virtuales: Debian 13 servidor, Fedora 45 servidor con SELinux en modo enforcing y firewalld, y openSUSE Tumbleweed con SELinux. En todas: SSH real con contraseña en los tres modos, instalar, desinstalar y restauración exacta de los ficheros PAM.

## Auditoría adversarial

Matriz de 75 pruebas en [red-team.md](red-team.md): 40 automatizadas (`scripts/red-team.sh`, `prueba-fase1.sh`, `prueba-firma.sh` y tests), 20 comprobadas a mano en VM o con móvil real, 15 por diseño o revisión del código, y 6 con una parte dinámica aún pendiente. `red-team.sh` ataca el servicio instalado como un usuario local sin privilegios (órdenes de root, datos ajenos, agotamiento del socket, mensajes malformados, servicio falso en la ruta del sistema) y prueba tokens y solicitudes simultáneas; todo correcto.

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
- **Root en el PC** puede saltarse PAM y modificar los archivos del programa, como con cualquier método de inicio de sesión. Ningún programa puede impedírselo; la app del PC solo detecta los cambios (`dpkg --verify`).
- **Revocación de atestaciones:** se consulta al vincular cuando hay Internet. Sin Internet y sin una lista reciente, se vincula igualmente y queda anotado. La atestación prueba el hardware y la app al vincular, no que un móvil siga siendo de fiar después: si se pierde, hay que quitarlo desde el PC. Robar el móvil no basta para aprobar, porque cada aprobación exige la huella.
- **Móvil comprometido a fondo:** un fallo en el TEE o en la biometría del fabricante queda fuera del alcance de la app. Desbloquear el bootloader para rootear borra las claves, y la atestación rechaza móviles con el bootloader desbloqueado.
- **Cortafuegos:** el puerto solo se abre para direcciones de red local, pero las redes públicas también usan esos rangos. Para limitarlo a tu red, activa las «redes de confianza».
- **Instalador:** `curl … | bash` ejecuta el script antes de comprobar nada. El script verifica la firma del paquete, pero no la suya propia. La instalación verificada del README sí lo comprueba todo. La primera vez, la clave pública sale del mismo repositorio (ver [firma-actualizaciones.md](firma-actualizaciones.md), «Límites»).
- **Cadena de suministro antes de firmar:** la firma no protege frente a código malicioso que entre en el código o en una dependencia antes de compilar. Lo mitigan los permisos mínimos del CI, las acciones fijadas por SHA, `cargo audit`, Dependabot y la revisión de cada cambio.
- **Nombre D-Bus:** el ayudante ocupa `org.ovirt.vdsm.Credentials`, el gestor de credenciales que escucha GNOME. En máquinas virtuales oVirt con su agente instalado habría conflicto; el ayudante lo detecta y no arranca.
- **Llavero de GNOME:** al entrar con el móvil queda bloqueado hasta que se usa la contraseña.
- **Redes de confianza (D5):** la red se reconoce por la dirección MAC del router, que cualquiera en esa red local conoce. Un punto de acceso que la clone pasa la comprobación. Reduce la exposición en redes ajenas (cafeterías, hoteles); **no es una defensa frente a un atacante que ya está en la red de confianza ni frente a uno que la imite**. La aprobación del móvil sigue exigiendo la huella.
- **Clave TLS en la base de datos (D8):** la clave privada del certificado del PC se guarda en `/var/lib/mobilelogin/db.sqlite` (0600, solo root). Una copia de seguridad de ese fichero la filtra: tratarla como un secreto. Con ella, alguien podría hacerse pasar por el PC ante un móvil ya vinculado (no puede aprobar accesos: eso exige la clave con huella del móvil). Si se filtra, revocar los móviles y volver a vincularlos tras borrar la base.
