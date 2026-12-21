<img src="docs/icono.svg" alt="" width="96" align="right">

# MobileLogin

**Inicia sesión en Linux aprobando con la huella en tu móvil Android.** Tu contraseña no se guarda en ningún sitio y sigue funcionando siempre.

- Al iniciar sesión o desbloquear GNOME, tu móvil te avisa: pones la huella y entras.
- Mientras tanto puedes escribir la contraseña como siempre.
- Sin cuentas, sin nube y sin servicios de Google: el móvil habla directamente con tu PC por la red local, cifrado con TLS 1.3.
- La app del móvil solo usa la Wi-Fi de casa (nunca datos móviles) y apenas consume batería.
- Software libre, licencia Apache-2.0.

*English: MobileLogin lets you unlock GNOME/GDM on Linux by approving with your fingerprint on Android. Self-hosted, no cloud, keys in the phone's secure hardware.*

## Instalación

### En el PC (Ubuntu 24.04 o posterior, GNOME)

Un solo comando:

```bash
curl -fsSL https://raw.githubusercontent.com/flowmaticc/mobilelogin/main/install.sh | bash
```

Descarga el último paquete `.deb`, comprueba la **firma** de MobileLogin y su suma SHA-256, lo instala con todo lo necesario y muestra el QR para descargar la app del móvil. Si la firma falta o no es válida, no instala nada.

> `curl … | bash` ejecuta el script sin comprobarlo antes. HTTPS protege la descarga, pero no garantiza quién publicó el fichero. Si prefieres comprobarlo todo antes de ejecutar nada, usa la instalación verificada.

#### Instalación verificada

```bash
cd "$(mktemp -d)"
TAG="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/flowmaticc/mobilelogin/releases/latest)"; TAG="${TAG##*/}"
echo "Última versión: $TAG"
for f in install.sh SHA256SUMS SHA256SUMS.sig; do
  curl -fsSLO "https://github.com/flowmaticc/mobilelogin/releases/download/$TAG/$f"
done
printf '%s\n' '-----BEGIN PUBLIC KEY-----' \
  'MCowBQYDK2VwAyEAwpah3TvKZH2mhznglnRvIsAauF08P0ieOaEwmegzJ0Y=' \
  '-----END PUBLIC KEY-----' > clave.pem
openssl pkey -pubin -in clave.pem -outform DER | sha256sum   # debe empezar por 11f2d674
openssl pkeyutl -verify -pubin -inkey clave.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
grep -x '[0-9a-f]\{64\}  install.sh' SHA256SUMS | sha256sum -c -
bash install.sh
```

Si alguna comprobación falla, no sigas. Huella completa de la clave pública: `11f2d674853496cbff2f399cfebbaab44e4ca62b1b6f34fe77449d58c40d4ab2`. Si puedes, compárala con una copia que no venga de esta misma página (por ejemplo, la de un equipo que ya lo tenga instalado: `/usr/share/mobilelogin/clave-actualizaciones.pem`). Cómo se firman las versiones: [docs/firma-actualizaciones.md](docs/firma-actualizaciones.md).

También puedes descargar `mobilelogin_amd64.deb` desde [Releases](https://github.com/flowmaticc/mobilelogin/releases/latest) e instalarlo con `sudo apt install ./mobilelogin_amd64.deb`.

### En el móvil (Android 10 o posterior, con huella)

Escanea este código con la cámara, o descarga [MobileLogin.apk](https://github.com/flowmaticc/mobilelogin/releases/latest/download/MobileLogin.apk):

<img src="docs/qr-apk.svg" alt="QR para descargar la app" width="200">

La app de escritorio también muestra este QR en «App para Android → Mostrar QR».

### Primeros pasos

1. En el PC, abre **«Inicio de sesión con el móvil»** desde el menú de aplicaciones.
2. Pulsa **Añadir móvil**. En la app del móvil, sigue el asistente y escanea el QR.
3. En **«Dónde usar el móvil»**, activa los sitios que quieras.

| Sitio | Cómo funciona |
| --- | --- |
| **Pantalla de inicio y de bloqueo** | Te llega un aviso al móvil. Puedes escribir la contraseña o aprobar en el móvil, lo que llegue antes. |
| **Comandos de administrador (sudo)** | Si el móvil está conectado, `sudo` espera tu aprobación hasta 20 s. Si la rechazas, no respondes o el móvil no está, pide la contraseña como siempre. |
| **Ventanas de administrador** | Instalar programas, cambiar ajustes del sistema…: igual que `sudo`. |

La contraseña sigue funcionando siempre. Aprobar `sudo` o una ventana de administrador da permisos de administrador; el móvil lo indica en la solicitud. Al desactivar un sitio o desinstalar MobileLogin, su configuración vuelve a ser exactamente la de antes.

### Actualizar

**Todo se actualiza solo:**

- **PC:** un temporizador de systemd busca versiones nuevas al arrancar y cada 6 horas. Las descarga de las publicaciones de GitHub, comprueba su SHA-256 y las instala. Es lo único que usa Internet. Se desactiva con `AUTO_UPDATE=no` en `/etc/mobilelogin/update.conf`; también hay un botón «Buscar ahora» en la app de escritorio.
- **Móvil:** el paquete del PC trae la app de su misma versión. Cuando el móvil se conecta con una versión anterior, la descarga **desde tu PC**, por la red local y sin Internet. Android solo la instala si está firmada con la misma clave que la app actual.
  - La primera actualización desde el PC pide tu confirmación: Android tiene que permitir que MobileLogin instale su propia actualización.
  - Desde entonces, en Android 12 o posterior, se descargan e instalan en segundo plano.
  - Google Play Protect puede pedir que confirmes cada versión nueva, porque la app no viene de Play Store.
- Desde la v0.1.0 hay que actualizar la app una vez a mano (QR de la app de escritorio).

### Desinstalar

```bash
sudo apt remove mobilelogin    # deja GDM, sudo y polkit exactamente como estaban
sudo apt purge mobilelogin     # además borra los móviles vinculados y el certificado del equipo
```

## Cómo funciona

```
GDM / pantalla de bloqueo
 ├─ gdm-password: pam_mobilelogin (avisa sin bloquear) → contraseña como siempre
 └─ gdm-ovirtcred: pam_mobilelogin (canjea el token de un solo uso)
        ▲ token por D-Bus, solo a gnome-shell
 mobilelogin-credentials ◄── mobilelogind (servicio, SQLite, TLS 1.3, mDNS)
                                   ▲ TLS 1.3 con certificado fijado en el QR
                              App Android (Keystore / StrongBox + BiometricPrompt)
```

1. **Vincular:** el PC muestra un QR con su dirección, un código de un solo uso (5 min) y la huella de su certificado TLS. El móvil crea dos claves P-256 en Android Keystore:
   - la de **autorización**, en StrongBox si existe, exige la huella en cada firma y se invalida si cambian las huellas;
   - la de **conexión** no exige huella y solo abre la sesión con el PC.
2. **Atestación:** al vincular, el PC verifica sin Internet la cadena de atestación de Android hasta las raíces de Google. Comprueba que la clave está en hardware, que exige biometría en cada firma, que el arranque está verificado, que el bootloader está bloqueado y que pertenece a la app MobileLogin.
3. **Iniciar sesión:** GDM pide la contraseña y, a la vez, el servicio envía al móvil un desafío de un solo uso. El desafío está ligado al equipo, al usuario, al servicio y a la hora, y muestra un código de 6 cifras que se ve en ambas pantallas.
4. **Aprobar:** la huella desbloquea una única firma. El PC la verifica con la clave pública registrada, la consume una sola vez y emite un token de un solo uso (30 s). GNOME lo recibe por su mecanismo de gestor de credenciales y entra.
5. **Red:** el PC se anuncia por mDNS (`_mobilelogin._tcp`), así que si cambia su IP el móvil lo vuelve a encontrar solo. La identidad la garantiza siempre el certificado fijado, no el anuncio.

### Seguridad

- El PC guarda solo **claves públicas**, nunca contraseñas ni secretos que den acceso.
- Una firma repetida, caducada, de otra solicitud o de un móvil revocado **se rechaza**.
- Si el móvil no está, se apaga o falla el servicio, **la contraseña sigue funcionando**: el módulo nunca bloquea la pila PAM.
- Limitaciones conocidas:
  - Al entrar con el móvil, el llavero de GNOME queda bloqueado hasta que se usa la contraseña.
  - No se consulta la lista de revocación de atestaciones de Google, porque requiere Internet.
  - Root en el PC puede saltarse PAM, como con cualquier método de inicio de sesión.

La última auditoría de seguridad y estabilidad está en [docs/auditoria.md](docs/auditoria.md).

## Desarrollo

| Carpeta | Contenido |
| --- | --- |
| `crates/proto` | Protocolo: mensajes, codificación canónica de lo que se firma y verificación ECDSA P-256 |
| `crates/daemon` | `mobilelogind`: servicio del PC, con atestación (`attest.rs`) y SQLite (`db.rs`) |
| `crates/ctl` | `mobilelogin-ctl`: administración por línea de comandos |
| `crates/phone-sim` | Móvil simulado para las pruebas automáticas |
| `pam/` | Módulo PAM en C (`mode=wait`, `notify`, `token`) |
| `gui/` | App de escritorio (GTK 4 / libadwaita) |
| `android/` | App de Android (Kotlin, sin AndroidX; única dependencia: ZXing para el QR) |
| `packaging/` | Paquete `.deb`, servicios de systemd, polkit, D-Bus y PAM |

```bash
sudo apt install build-essential libpam0g-dev libsqlite3-dev   # y Rust (rustup.rs)
cargo test
cargo build && B=target/debug scripts/prueba-fase1.sh          # extremo a extremo con el móvil simulado
packaging/build-deb.sh                                          # crea target/mobilelogin_<versión>_amd64.deb
```

Prueba los cambios de PAM y GDM **en una máquina virtual**, nunca en tu equipo principal. `scripts/dev-instalar.sh` construye el `.deb` y lo instala, igual que lo haría un usuario.

Para publicar una versión, sube una etiqueta `vX.Y.Z`. GitHub Actions construye el `.deb` y la APK firmada y los publica en Releases.

## Licencia

[Apache-2.0](LICENSE). Dependencias principales: rustls, aws-lc-rs, p256 (RustCrypto), rusqlite, tokio y x509-parser en el PC; ZXing en Android. Todas con licencias compatibles (MIT, Apache-2.0, ISC).
