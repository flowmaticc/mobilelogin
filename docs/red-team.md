# Auditoría adversarial («red team») — v0.3.1

La pregunta de fondo es: **¿puede alguien conseguir que Linux le deje entrar sin que el propietario
lo apruebe en su móvil (o sin su contraseña)?** Para responderla no se ataca la criptografía
(ECDSA, TLS 1.3), sino los bordes: las rutas de autenticación, el ciclo de vida de los móviles,
el aislamiento entre usuarios y procesos, Android, las actualizaciones y el acceso físico.

Son 75 pruebas en 7 áreas, propuestas por un revisor externo. Cada una indica cómo se comprueba:

- ****A****: automatizada y reproducible: `scripts/red-team.sh` (RT-xx), `scripts/prueba-fase1.sh` (F-xx), `scripts/prueba-firma.sh`, tests de Rust
- ****M****: comprobada a mano, en una VM o con un móvil real; el resultado está en [auditoria.md](auditoria.md)
- ****D****: por diseño o revisión del código, sin prueba dinámica propia
- ****P****: pendiente

`red-team.sh` se ejecuta en una VM desechable, contra el servicio instalado y un usuario local sin
privilegios. Última ejecución: 22/12/2026, Ubuntu 26.04, todo correcto.

Esto es una revisión interna, no una auditoría independiente.

## 1. PAM y pantalla de inicio (15)

- **1**: Sin móvil conectado, sudo/polkit/GDM/login piden la contraseña *(Resultado esperado: Se llega a la contraseña; Cómo: M (matriz PAM en VM))*
- **2**: Servicio parado: la contraseña funciona *(Resultado esperado: Se llega a la contraseña; Cómo: M (Ubuntu, Debian, Fedora, openSUSE))*
- **3**: Contraseña incorrecta + móvil que aprueba, en modo estricto *(Resultado esperado: No entra; Cómo: M (VM, usuario de prueba))*
- **4**: Contraseña correcta + móvil que rechaza o no responde, en modo estricto *(Resultado esperado: No entra)*
  - *Cómo:* M (Ubuntu, Debian, Fedora, openSUSE; SSH real)
- **5**: Modo estricto en pilas de tipo Red Hat (`sufficient pam_unix` dentro de un `include`) *(Resultado esperado: El móvil se evalúa igualmente (`substack`); Cómo: M (Fedora: fallo encontrado y corregido))*
- **6**: La pantalla de inicio y la consola nunca exigen el móvil *(Resultado esperado: `strict gdm` se niega; login no se toca; Cómo: D + M)*
- **7**: Servicio falso de un usuario normal en `/run/mobilelogin/ctl.sock` *(Resultado esperado: PAM lo ignora («no es de root»); Cómo: A (RT-13))*
- **8**: Desactivar un sitio o desinstalar *(Resultado esperado: Ficheros PAM idénticos a los originales (md5); Cómo: M (las cuatro distros))*
- **9**: Ficheros PAM fuera de `/etc/pam.d` (openSUSE, polkit en Ubuntu) *(Cómo: M (openSUSE))*
  - *Resultado esperado:* Copia marcada en `/etc`, que se borra al desactivar
- **10**: `sudo -i` que solo delega en `sudo` *(Resultado esperado: No se toca (hereda); Cómo: M (Fedora))*
- **11**: El módulo solo pregunta por el usuario de PAM, validado *(Cómo: D (F-8: el móvil no aprueba a otro usuario))*
  - *Resultado esperado:* Nombre validado igual en el módulo y en el servicio
- **12**: Token de GNOME canjeado en la pantalla de bloqueo de OTRO usuario *(Resultado esperado: Rechazado (el usuario debe coincidir))*
  - *Cómo:* A (`scripts/prueba-red-team-dinamica.sh`: token de otro usuario, reutilizado, inventado y caducado)
- **13**: Aprobación con contraseña escrita a la vez (GDM en paralelo) *(Resultado esperado: Gana lo primero y la solicitud se cancela; Cómo: M (Pixel, 0.2.x))*
- **14**: Otros módulos PAM ajenos que devuelvan `PAM_IGNORE` (p. ej. pam_pkcs11) *(Resultado esperado: MobileLogin no convierte un fallo en éxito)*
  - *Cómo:* D (`required`/`[success=done default=ignore]`)
- **15**: SELinux: sshd, pantalla de inicio y polkit pueden hablar con el servicio, y nadie más gana permisos *(Resultado esperado: Política propia `mobilelogind_t`; Cómo: M (Fedora 45, openSUSE))*

## 2. Vinculación y revocación (12)

- **16**: Reutilizar un QR ya usado *(Resultado esperado: Rechazado; Cómo: A (F-1))*
- **17**: QR caducado (5 min) *(Resultado esperado: Rechazado; Cómo: A (`scripts/prueba-red-team-dinamica.sh`))*
- **18**: Un usuario normal crea un código de vinculación *(Resultado esperado: Denegado (solo root); Cómo: A (RT-06))*
- **19**: Vincular con una app de otra firma *(Resultado esperado: Rechazado; Cómo: M (Galaxy A7 real) + A (tests))*
- **20**: Vincular sin conocer la firma oficial (falta `apk.json`) *(Resultado esperado: Rechazado; Cómo: A (F-13))*
- **21**: Vincular sin atestación de hardware *(Resultado esperado: Rechazado; Cómo: A (F-12))*
- **22**: Móvil con bootloader desbloqueado o arranque no verificado *(Resultado esperado: Rechazado; Cómo: A (tests con descripciones sintéticas))*
- **23**: Certificado de atestación revocado por Google *(Resultado esperado: Rechazado (si hay lista); Cómo: A (tests))*
- **24**: Móvil revocado intenta conectar o aprobar *(Resultado esperado: Rechazado; su conexión se corta; Cómo: A (F-9))*
- **25**: Quitar un móvil desde el propio móvil (con huella) *(Resultado esperado: Revocado en el PC y en el móvil)*
  - *Cómo:* M (A7 real; fallo de respuesta perdida corregido)
- **26**: Un usuario quita el móvil de otro *(Resultado esperado: Denegado; Cómo: A (RT-08))*
- **27**: Reinstalar la app o perder el móvil *(Resultado esperado: Claves nuevas; el viejo se quita desde el PC)*
  - *Cómo:* A (`scripts/prueba-red-team-dinamica.sh`: el móvil revocado desde el PC ya no aprueba)

## 3. Protocolo y criptografía (12)

- **28**: Repetir una aprobación capturada *(Resultado esperado: Rechazada; Cómo: A (F-3))*
- **29**: Firma antigua aplicada a una solicitud nueva *(Resultado esperado: Rechazada; Cómo: A (F-7, RT-19))*
- **30**: Solicitudes simultáneas de dos usuarios *(Resultado esperado: El móvil solo aprueba la de su usuario; Cómo: A (RT-18))*
- **31**: Caducidad de la solicitud *(Resultado esperado: No da acceso; Cómo: A (F-6))*
- **32**: Acción (bloquear, reiniciar…) firmada con la clave sin huella *(Resultado esperado: Rechazada; Cómo: A (F-8b))*
- **33**: Repetir la firma de una acción *(Resultado esperado: Rechazada; Cómo: A (F-8b))*
- **34**: PC impostor con otro certificado *(Resultado esperado: El móvil no habla con él; Cómo: A (F-10))*
- **35**: Cliente sin TLS *(Resultado esperado: Sin respuesta legible; Cómo: A (F-11))*
- **36**: Mensajes enormes o a medias del PC al móvil *(Resultado esperado: Cortados (64 KiB, 30 s); Cómo: M (A7 contra PC falso))*
- **37**: Mensajes malformados al socket de control *(Resultado esperado: El servicio sigue vivo; Cómo: A (RT-12))*
- **38**: DER de atestación malformado o ambiguo *(Resultado esperado: Rechazado sin pánico)*
  - *Cómo:* A (tests: DER estricto + 50 000 mutaciones + 30 cadenas reales)
- **39**: Anuncios mDNS falsos *(Resultado esperado: Solo descubren; el certificado fijado decide; Cómo: D + A (F-10))*

## 4. D-Bus y aislamiento entre usuarios (10)

- **40**: Usuario normal pide una autenticación *(Resultado esperado: Denegado; Cómo: A (RT-01))*
- **41**: Usuario normal envía avisos *(Resultado esperado: Denegado; Cómo: A (RT-02))*
- **42**: Usuario normal canjea un token *(Resultado esperado: Denegado; Cómo: A (RT-03))*
- **43**: Usuario normal cancela solicitudes ajenas *(Resultado esperado: Denegado; Cómo: A (RT-04))*
- **44**: Usuario normal se suscribe a los tokens *(Resultado esperado: Denegado; Cómo: A (RT-05))*
- **45**: Token reutilizado *(Resultado esperado: Rechazado; Cómo: A (RT-15))*
- **46**: Token inventado *(Resultado esperado: Rechazado; Cómo: A (RT-16))*
- **47**: Token caducado (30 s) *(Resultado esperado: Rechazado; Cómo: A (RT-17))*
- **48**: Un proceso que no es gnome-shell recibe el token por D-Bus *(Cómo: D (`mobilelogin-credentials`) · P dinámica)*
  - *Resultado esperado:* El ayudante solo lo entrega a gnome-shell del usuario
- **49**: Un usuario ve móviles o actividad de otros *(Resultado esperado: No ve nada ajeno; Cómo: A (RT-09))*

## 5. Android y atestación (10)

- **50**: La clave de autorización exige huella en cada firma *(Resultado esperado: Atestación lo comprueba; Cómo: A (tests) + M (Pixel, A7))*
- **51**: La clave privada no sale del Keystore *(Resultado esperado: No exportable (atestación TEE/StrongBox); Cómo: D)*
- **52**: App modificada o con otra firma *(Resultado esperado: Rechazada al vincular; Cómo: M (A7))*
- **53**: Instalar una APK antigua encima *(Resultado esperado: Android lo impide (versionCode); Cómo: D)*
- **54**: Actualización de la app con trozos desordenados, repetidos o de más *(Resultado esperado: Descartada; Cómo: D (código) · P dinámica)*
- **55**: Códigos de vinculación por enlace, otra app o adb *(Resultado esperado: Ignorados en la app publicada)*
  - *Cómo:* M (A7: QR inyectado ignorado; manifiesto de la release sin enlace)
- **56**: Pantallas internas abiertas desde fuera *(Resultado esperado: No exportadas; Cómo: M (A7: adb no puede abrirlas))*
- **57**: Toques bajo una ventana superpuesta *(Resultado esperado: Ignorados; Cómo: D (`filterTouchesWhenObscured`))*
- **58**: Depuración USB activa *(Resultado esperado: Aviso en la app; Cómo: M (A7))*
- **59**: Fallos del TEE o de la biometría del fabricante *(Resultado esperado: Fuera del alcance de la app; Cómo: D (riesgo residual documentado))*

## 6. Actualizaciones y cadena de suministro (8)

- **60**: Paquete modificado después de firmar *(Resultado esperado: Rechazado; Cómo: A (prueba-firma))*
- **61**: Firma ausente, inválida o de otra clave *(Resultado esperado: Rechazado; Cómo: A (prueba-firma))*
- **62**: SHA256SUMS alterado *(Resultado esperado: Rechazado; Cómo: A (prueba-firma))*
- **63**: Mezcla de ficheros de dos versiones (caché de GitHub) *(Cómo: M)*
  - *Resultado esperado:* Rechazado; el instalador descarga todo de la misma versión
- **64**: Paquete .deb/.rpm de otra versión *(Resultado esperado: Rechazado; Cómo: A (CI: `--verify`))*
- **65**: Dependencias con avisos de seguridad *(Resultado esperado: El CI falla; Cómo: A (`cargo audit`))*
- **66**: Acciones de GitHub sin fijar o permisos de escritura de más *(Resultado esperado: El CI falla; Cómo: A (trabajo «Acciones fijadas por SHA»))*
- **67**: Código malicioso antes de firmar (cuenta o dependencia comprometidas) *(Resultado esperado: Mitigado, no evitado; Cómo: D (riesgo residual))*

## 7. Recuperación y acceso físico (8)

- **68**: Perder el móvil con modo estricto activo
  - *Resultado esperado:* Recuperación por consola o modo de recuperación
  - *Cómo:* A (`scripts/prueba-pam.sh`: en estricto, sin móvil o sin servicio no se entra) + D (recuperación por consola, [modo-estricto.md](modo-estricto.md))
- **69**: Cambiar el modo de un sitio sin ser administrador *(Resultado esperado: Denegado; Cómo: D (pkexec/root))*
- **70**: Agotar el socket con conexiones ociosas *(Resultado esperado: root (PAM) sigue atendido; Cómo: A (RT-11))*
- **71**: Leer la base de datos o modificar el programa como usuario *(Resultado esperado: Denegado; Cómo: A (RT-10))*
- **72**: Root modifica el programa *(Resultado esperado: No se puede impedir; la app del PC lo detecta; Cómo: D (riesgo residual))*
- **73**: Móvil fuera de las redes de confianza *(Resultado esperado: No atendido; Cómo: A (F-8c))*
- **74**: Cortafuegos: solo red local, sin tocar reglas ajenas *(Resultado esperado: Correcto; Cómo: M (ufw en Ubuntu, firewalld en Fedora))*
- **75**: Reinicio del PC con el móvil vinculado *(Resultado esperado: El móvil se reconecta solo; Cómo: M (A7: 10 s))*

## Resumen

| | Número |
| --- | --- |
| Automatizadas (A) | 44 |
| Comprobadas a mano (M, sin A) | 20 |
| Por diseño o código (D, sin A ni M) | 15 |
| Con una parte dinámica pendiente (P) | 2 |

Pendientes de prueba dinámica: entrega del token solo a gnome-shell (48; necesita una sesión de GNOME con D-Bus) y actualización de la app con trozos alterados (54; el control está en la app Android y necesita un móvil o emulador). Ninguna tiene un fallo conocido: falta demostrarlas con una prueba reproducible. Las pruebas 12, 17, 27 y 68 se demostraron el 2026-12-22 (Ubuntu 26.04, móvil simulado).