# Firma de las versiones

Desde la 0.2.8, cada versión publicada lleva `SHA256SUMS.sig`, una firma Ed25519 del fichero `SHA256SUMS`. El actualizador automático de los PC y el instalador solo instalan si la firma es válida **y** el SHA-256 del paquete coincide con el `SHA256SUMS` firmado. Si falta algo o no cuadra, no instalan nada.

## Por qué

Antes, el paquete y su `SHA256SUMS` se descargaban del mismo sitio. Eso detecta una descarga corrupta, pero quien pudiera publicar en el repositorio (una cuenta robada, un token filtrado o un fallo del CI) podía cambiar ambos a la vez. Los PC lo habrían instalado como root sin notar nada.

La clave privada de firma **no está en GitHub**: está en un USB del mantenedor. Quien controle el repositorio puede publicar lo que quiera, pero sin esa clave ningún PC con MobileLogin 0.2.8 o posterior lo instalará.

## Claves

| | Dónde |
| --- | --- |
| Privada | USB del mantenedor: `MobileLogin - clave de firma de actualizaciones (NO COMPARTIR).txt` (PEM con unas líneas de notas delante) |
| Pública | `packaging/clave-actualizaciones.pem` en el repositorio, `/usr/share/mobilelogin/clave-actualizaciones.pem` en cada PC y copiada dentro de `install.sh` |
| Huella SHA-256 de la pública | `11f2d674853496cbff2f399cfebbaab44e4ca62b1b6f34fe77449d58c40d4ab2` |

El actualizador usa la clave pública **del paquete ya instalado**, nunca una descargada junto a la actualización.

## Publicar una versión

1. Subir la versión en `Cargo.toml`/`Cargo.lock`, fusionar en `main` y crear la etiqueta: `git tag -a vX.Y.Z -m "…" && git push origin vX.Y.Z`.
2. El CI (`release.yml`) compila y crea la publicación como **borrador**, con el .deb, la APK, `install.sh` y `SHA256SUMS`. Un borrador no aparece en «latest»: no lo ve ni el actualizador ni el instalador.
3. Con el USB conectado: `scripts/firmar-version.sh vX.Y.Z`. El script:
   - descarga el borrador y comprueba que cada fichero coincide con `SHA256SUMS` y que no sobra ni falta ninguno;
   - comprueba que el .deb es esa versión y que lleva esta misma clave pública;
   - firma, verifica la firma con la clave pública del repositorio, la sube y publica la versión.

## Si se pierde el USB (sin copia)

No se pueden publicar actualizaciones que los PC acepten solos. Hay que generar una clave nueva y publicar una versión con la clave nueva dentro. Los PC no la instalarán solos: cada usuario tendrá que actualizar a mano con la instalación verificada del README. **Guarda una copia del fichero en otro sitio seguro.**

## Si alguien copia la clave privada

Puede firmar paquetes que los PC aceptarían. Rotarla cuanto antes:

1. Generar una clave nueva: `openssl genpkey -algorithm ed25519 -out NUEVA.pem` y guardarla en el USB.
2. Poner su parte pública en `packaging/clave-actualizaciones.pem` (`openssl pkey -in NUEVA.pem -pubout`) y en `install.sh`, y su huella aquí y en el README.
3. Publicar esa versión firmada **con la clave antigua**. Los PC la aceptan porque aún confían en la antigua, y a partir de ahí confían solo en la nueva.
4. Destruir la clave antigua.

Si se sospecha que el atacante ya ha publicado algo, la rotación por actualización no basta: avisar a los usuarios para que reinstalen con la instalación verificada.

## Límites

- `curl … | bash` ejecuta `install.sh` antes de poder comprobar nada. El script comprueba la firma del paquete, pero no la suya propia. Por eso el README ofrece la instalación verificada, que comprueba la firma de `install.sh` antes de ejecutarlo.
- La primera vez, la clave pública se obtiene de este mismo repositorio. Si alguien lo controla, puede cambiar también la clave que se muestra. La firma protege sobre todo a los PC **ya instalados**. Para una instalación nueva conviene comparar la huella con una copia independiente.
- La firma no protege frente a código malicioso que entre en el propio código fuente o en una dependencia **antes** de compilar (cadena de suministro). Para eso están el CI con permisos mínimos y acciones fijadas por SHA, `cargo audit` y Dependabot, y revisar cada cambio.
- La app de Android que el PC ofrece al móvil va dentro del .deb firmado. Además, Android solo instala una actualización si está firmada con el mismo certificado que la app instalada.
