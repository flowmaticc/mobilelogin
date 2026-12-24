# Requisitos para publicar MobileLogin en Debian y Ubuntu

Fecha de revisión: 2026-12-22. Versión revisada: 0.3.1.

**Cómo leer las marcas:**
- **[comprobado]**: verificado en este repositorio, con `lintian` o en los índices de Ubuntu 27.04 y de Debian unstable.
- **[Policy]**: confirmado en el texto de Debian Policy 4.7.4.1.
- **[web]**: visto en resultados de búsqueda o en la documentación de Ubuntu.
- **[por confirmar]**: norma conocida de Debian que aún no se ha contrastado con el texto oficial.

## Requisito transversal: justificar cada línea

Todo el proyecto se analiza línea a línea y cada línea debe poder justificarse: qué hace, por qué
está y qué pasaría si se quitara. Lo que no se pueda justificar se corrige o se elimina.
Ver el [inventario](#inventario-del-análisis-línea-a-línea).

Importa además porque 40 de los 46 commits llevan `Co-Authored-By` de un asistente de IA.
Debian aprobó en 2026 el «uso responsable de IA generativa»
([GR 2026-002](https://www.debian.org/vote/2026/vote_002)): quien envía debe entender, revisar y
probar lo que envía, y es responsable de ello **[web]**.

## 1. Camino de entrada

Primero Debian (unstable) y de ahí Ubuntu lo sincroniza; es la vía que Ubuntu prefiere
([New packages](https://ubuntu.com/project/docs/how-ubuntu-is-made/processes/new-packages/)) **[web]**.

- [ ] Abrir un ITP en Debian (bug contra `wnpp`) **[web]**
- [ ] Preparar el paquete fuente y subirlo a mentors.debian.net **[web]**
- [ ] Pedir padrino (RFS contra `sponsorship-requests`) **[web]**
- [ ] Pasar la cola NEW de Debian (revisión de licencias y del paquete) **[por confirmar]**
- [ ] Ubuntu: si no llega por sincronización automática, bug `needs-packaging` o de sync en Launchpad **[web]**

**Plazos [web, fuentes secundarias]:** Ubuntu 27.04 deja de importar de Debian el 2027-02-25.
Debian 14 «forky» congela transiciones el 2027-03-15, parcialmente el 04-15 y más el 05-15.
Llegar a 27.04 es muy poco realista; el objetivo razonable es Debian unstable y Ubuntu 27.10.

## 2. Bloqueos (sin resolverlos no se acepta)

- **B1**: No hay paquete fuente Debian: `build-deb.sh` monta un binario con `dpkg-deb` **[comprobado]**
  - *Qué hay que hacer:* Crear `debian/` (`control`, `rules`, `changelog`, `copyright`, `source/format`, `watch`, `tests/`) con debhelper
- **B2**: Se compila con crates descargados de crates.io **[comprobado]**
  - *Qué hay que hacer:* Compilar sin red **[Policy]**, con los crates empaquetados en Debian ([política del equipo Rust](https://rust-team.pages.debian.net/book/policy.html)) **[por confirmar]**
- **B3**: `rusqlite` 0.44: Debian tiene 0.40.2 y Ubuntu 27.04, 0.29. `qrcode` 0.15: ambos 0.14.1. `base64` 0.22: Debian solo 0.23 **[comprobado]**
  - *Qué hay que hacer:* Adaptar el código a las versiones de Debian (`base64` 0.23, `rusqlite` 0.40, `qrcode` 0.14) o actualizar esos paquetes con el equipo Rust
- **B4**: `mobilelogin-update` se actualiza solo desde GitHub **[comprobado]**
  - *Qué hay que hacer:* Quitarlo del paquete de la distro, junto con su temporizador, clave, botón «Buscar ahora» y dependencia de `curl` **[por confirmar]**
- **B5**: El paquete puede llevar una APK ya compilada, y el PC la ofrece al móvil **[comprobado]**
  - *Qué hay que hacer:* Fuera del paquete: en Debian todo se compila desde el fuente. La app se distribuye aparte
- **B6**: `postinst` y `prerm` cambian `/etc/pam.d/{gdm-password,sudo,sshd,polkit-1}`, que son de otros paquetes (vía `mobilelogin-gdm`) **[comprobado]**
  - *Qué hay que hacer:* Rediseñar: los scripts del paquete no deben tocar ficheros ajenos. La Policy dice que los scripts no deben alterar un conffile de ningún paquete **[Policy]**. Estudiar `pam-auth-update`, que no permite activar por servicio tal como ahora **[por confirmar]**
- **B7**: `postinst` abre puertos en ufw/firewalld **[comprobado]**
  - *Qué hay que hacer:* No cambiar el cortafuegos al instalar; documentarlo o hacerlo solo a petición del usuario **[por confirmar]**
- **B8**: `postinst` usa `systemctl` a mano **[comprobado]** *(Qué hay que hacer: Usar `dh_installsystemd`)*
- **B9**: `gradle-wrapper.jar` (binario sin fuente) en el repositorio **[comprobado]**
  - *Qué hay que hacer:* Excluirlo del tarball original (`Files-Excluded`, sufijo `+ds`) o no incluir `android/` **[por confirmar]**

## 3. Errores y avisos de `lintian` sobre el `.deb` actual [comprobado]

- [ ] `unstripped-binary-or-object` (la Policy pide binarios sin símbolos **[Policy]**): `mobilelogind`, `mobilelogin-ctl`, `pam_mobilelogin.so`
- [ ] `copyright-file-contains-full-apache-2-license` y `copyright-not-using-common-license-for-apache2`
- [ ] `copyright-without-copyright-notice`
- [ ] `no-changelog`
- [ ] `file-in-etc-not-marked-as-conffile`: `/etc/xdg/autostart/org.mobilelogin.Badge.desktop`
- [ ] `no-manual-page` en los 9 ejecutables
- [ ] `extended-description-line-too-long`

Para repetirlo: `packaging/build-deb.sh && lintian -i --pedantic target/mobilelogin_*_amd64.deb`

## 4. Licencias y metadatos

- [ ] Titular de copyright con nombre y año
- [ ] `debian/copyright` en formato DEP-5, incluidas las raíces de Google y los certificados de prueba (`tests-data/`) **[por confirmar]**
- [ ] Confirmar que esos certificados se pueden redistribuir bajo la DFSG **[por confirmar]**
- [ ] `Maintainer` con persona y correo que funcionen (ahora `noreply@github.com`) **[comprobado]**
- [ ] Descripción del paquete en inglés **[por confirmar]**

## 5. Lo que un revisor cuestionará

- El servicio corre como root y escucha en `0.0.0.0:47200` desde la instalación.
- Se usa el nombre D-Bus `org.ovirt.vdsm.Credentials`, que pertenece a oVirt.
- `mobilelogin-ctl` está en `/usr/sbin`, pero tiene órdenes que se usan sin root.
- Es un módulo de autenticación nuevo: conviene una auditoría externa (hoy solo hay interna).
- Para entrar en `main` de Ubuntu (no hace falta para `universe`) habría que pasar además el MIR.

## 6. Sin comprobar todavía

- Dependencias indirectas y *features* de los crates.
- Texto oficial de la política del equipo Rust y de la GR, y las marcas **[por confirmar]**.

## Inventario del análisis línea a línea

Estado: ⬜ pendiente · 🔎 analizada con fallos por corregir · ✅ justificada.

| Estado | Fichero | Líneas |
| --- | --- | ---: |
| ⬜ | `crates/daemon/src/main.rs` | 1388 |
| ⬜ | `crates/daemon/src/attest.rs` | 906 |
| ⬜ | `gui/mobilelogin-settings` | 649 |
| ⬜ | `crates/proto/src/lib.rs` | 612 |
| ⬜ | `crates/phone-sim/src/main.rs` | 451 |
| ⬜ | `crates/daemon/src/db.rs` | 410 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/MainActivity.kt` | 385 |
| 🔎 | [`pam/pam_mobilelogin.c`](analisis/pam_mobilelogin.md) | 384 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/LinkService.kt` | 349 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/HostActivity.kt` | 308 |
| ⬜ | `crates/ctl/src/main.rs` | 296 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Updater.kt` | 285 |
| ⬜ | `packaging/mobilelogin-gdm` | 262 |
| ⬜ | `android/gradlew` | 248 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/WizardActivity.kt` | 244 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/ScanActivity.kt` | 217 |
| ⬜ | `scripts/red-team.sh` | 204 |
| ⬜ | `LICENSE` | 202 |
| ⬜ | `README.md` | 181 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Hub.kt` | 159 |
| ⬜ | `scripts/prueba-fase1.sh` | 152 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Proto.kt` | 150 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/ApprovalActivity.kt` | 147 |
| ⬜ | `docs/red-team.md` | 141 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Link.kt` | 140 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Notifications.kt` | 135 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Keys.kt` | 133 |
| ⬜ | `packaging/mobilelogin-update` | 121 |
| ⬜ | `.github/workflows/release.yml` | 118 |
| ⬜ | `android/gradlew.bat` | 112 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Discovery.kt` | 110 |
| ⬜ | `docs/auditoria.md` | 104 |
| ⬜ | `packaging/mobilelogin-credentials` | 102 |
| ⬜ | `.github/workflows/ci.yml` | 94 |
| ⬜ | `scripts/prueba-firma.sh` | 93 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Store.kt` | 93 |
| ⬜ | `install.sh` | 92 |
| ⬜ | `android/app/src/main/AndroidManifest.xml` | 82 |
| ⬜ | `packaging/mobilelogin-firewall` | 78 |
| ⬜ | `scripts/firmar-version.sh` | 71 |
| ⬜ | `packaging/build-rpm.sh` | 66 |
| ⬜ | `packaging/mobilelogin-mdns` | 65 |
| ⬜ | `packaging/selinux/mobilelogin.cil` | 60 |
| ⬜ | `packaging/stage.sh` | 57 |
| ⬜ | `gui/mobilelogin-badge` | 56 |
| ⬜ | `android/app/build.gradle.kts` | 53 |
| ⬜ | `docs/modo-estricto.md` | 52 |
| ⬜ | `docs/firma-actualizaciones.md` | 50 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Biometric.kt` | 49 |
| ⬜ | `scripts/simulador.sh` | 36 |
| ⬜ | `packaging/org.mobilelogin.policy` | 36 |
| ⬜ | `SECURITY.md` | 36 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Security.kt` | 31 |
| ⬜ | `Cargo.toml` | 31 |
| ⬜ | `scripts/dev-instalar.sh` | 30 |
| ⬜ | `packaging/mobilelogind.service` | 29 |
| ⬜ | `gui/org.mobilelogin.Settings.svg` | 29 |
| ⬜ | `docs/icono.svg` | 29 |
| ⬜ | `packaging/build-deb.sh` | 28 |
| ⬜ | `packaging/lib/post-install` | 26 |
| ⬜ | `crates/daemon/Cargo.toml` | 25 |
| ⬜ | `scripts/vm-polkit-pruebas.sh` | 24 |
| ⬜ | `packaging/mobilelogin-mdns.service` | 23 |
| ⬜ | `crates/phone-sim/Cargo.toml` | 22 |
| ⬜ | `packaging/mobilelogin-credentials.service` | 21 |
| ⬜ | `crates/ctl/Cargo.toml` | 18 |
| ⬜ | `android/settings.gradle.kts` | 18 |
| ⬜ | `android/app/src/main/res/drawable/ic_stat_mobilelogin.xml` | 18 |
| ⬜ | `android/app/src/main/res/drawable/ic_launcher_monochrome.xml` | 18 |
| ⬜ | `android/app/src/main/res/drawable/ic_launcher_foreground.xml` | 18 |
| ⬜ | `android/app/src/main/kotlin/org/mobilelogin/app/Ui.kt` | 18 |
| ⬜ | `.github/dependabot.yml` | 18 |
| ⬜ | `crates/proto/Cargo.toml` | 17 |
| ⬜ | `packaging/debian/control` | 16 |
| ⬜ | `android/app/src/debug/AndroidManifest.xml` | 16 |
| ⬜ | `packaging/org.mobilelogin.credentials.conf` | 13 |
| ⬜ | `packaging/lib/pre-remove` | 13 |
| ⬜ | `packaging/mobilelogin-update.timer` | 11 |
| ⬜ | `gui/org.mobilelogin.Settings.desktop` | 11 |
| ⬜ | `packaging/debian/postrm` | 10 |
| ⬜ | `crates/daemon/attestation-roots/README.md` | 9 |
| ⬜ | `android/gradle/wrapper/gradle-wrapper.properties` | 9 |
| ⬜ | `packaging/mobilelogin-update.service` | 8 |
| ⬜ | `gui/org.mobilelogin.Badge.desktop` | 8 |
| ⬜ | `.gitignore` | 8 |
| ⬜ | `packaging/debian/prerm` | 7 |
| ⬜ | `packaging/debian/postinst` | 7 |
| ⬜ | `packaging/pam.d/mobilelogin-test` | 6 |
| ⬜ | `android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml` | 6 |
| ⬜ | `android/app/src/main/res/drawable/ic_launcher_background.xml` | 5 |
| ⬜ | `android/gradle.properties` | 4 |
| ⬜ | `.cargo/audit.toml` | 4 |
| ⬜ | `android/build.gradle.kts` | 3 |
| ⬜ | `docs/qr-apk.svg` | 1 |

Ficheros generados o de datos: no se justifican línea a línea, sino por origen y necesidad:
`Cargo.lock`, `gradle-wrapper.jar`, raíces de atestación, clave pública y `tests-data/`.
