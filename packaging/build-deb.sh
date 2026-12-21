#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Construye el paquete .deb de MobileLogin para el PC.
#   VERSION=0.1.0 REPO=propietario/repositorio packaging/build-deb.sh
# Requiere: cargo, gcc, libpam0g-dev, libsqlite3-dev, dpkg-deb.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)}"
REPO="${REPO:-flowmaticc/mobilelogin}"
ARCH="$(dpkg --print-architecture)"
MULTIARCH="$(gcc -print-multiarch)"
CARGO="${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}"

"$CARGO" build --release --locked -p mobilelogind -p mobilelogin-ctl
mkdir -p target
gcc -O2 -Wall -Wextra -Werror -fPIC -shared -o target/pam_mobilelogin.so pam/pam_mobilelogin.c -lpam

R="target/deb/mobilelogin"
rm -rf "$R"
install -D -m 0755 target/release/mobilelogind            "$R/usr/sbin/mobilelogind"
install -D -m 0755 target/release/mobilelogin-ctl         "$R/usr/sbin/mobilelogin-ctl"
install -D -m 0755 packaging/mobilelogin-gdm              "$R/usr/sbin/mobilelogin-gdm"
install -D -m 0755 packaging/mobilelogin-mdns             "$R/usr/sbin/mobilelogin-mdns"
install -D -m 0755 packaging/mobilelogin-credentials      "$R/usr/sbin/mobilelogin-credentials"
install -D -m 0755 packaging/mobilelogin-update           "$R/usr/sbin/mobilelogin-update"
install -D -m 0755 packaging/mobilelogin-firewall         "$R/usr/sbin/mobilelogin-firewall"
install -D -m 0644 packaging/mobilelogin-update.timer     "$R/usr/lib/systemd/system/mobilelogin-update.timer"
install -D -m 0644 target/pam_mobilelogin.so              "$R/usr/lib/$MULTIARCH/security/pam_mobilelogin.so"
install -D -m 0755 gui/mobilelogin-settings               "$R/usr/bin/mobilelogin-settings"
install -D -m 0755 gui/mobilelogin-badge                  "$R/usr/bin/mobilelogin-badge"
install -D -m 0644 gui/org.mobilelogin.Badge.desktop      "$R/etc/xdg/autostart/org.mobilelogin.Badge.desktop"
install -D -m 0644 gui/org.mobilelogin.Settings.desktop   "$R/usr/share/applications/org.mobilelogin.Settings.desktop"
install -D -m 0644 gui/org.mobilelogin.Settings.svg       "$R/usr/share/icons/hicolor/scalable/apps/org.mobilelogin.Settings.svg"
install -D -m 0644 packaging/pam.d/gdm-ovirtcred          "$R/usr/share/mobilelogin/gdm-ovirtcred"
install -D -m 0644 packaging/clave-actualizaciones.pem   "$R/usr/share/mobilelogin/clave-actualizaciones.pem"
install -D -m 0644 packaging/org.mobilelogin.policy       "$R/usr/share/polkit-1/actions/org.mobilelogin.policy"
install -D -m 0644 packaging/org.mobilelogin.credentials.conf "$R/usr/share/dbus-1/system.d/org.mobilelogin.credentials.conf"
for u in mobilelogind mobilelogin-mdns mobilelogin-credentials mobilelogin-update; do
  install -D -m 0644 "packaging/$u.service" "$R/usr/lib/systemd/system/$u.service"
done
install -D -m 0644 LICENSE "$R/usr/share/doc/mobilelogin/copyright"
# APK de esta misma versión (la publicación la compila antes): el PC se la ofrece al móvil.
#   APK=ruta/MobileLogin.apk APK_VERSION_CODE=N packaging/build-deb.sh
APK_VERSION=""
if [[ -n "${APK:-}" ]]; then
  install -D -m 0644 "$APK" "$R/usr/share/mobilelogin/MobileLogin.apk"
  # APK_SIGNER_SHA256: huella del certificado de firma; el PC solo vinculará apps firmadas así.
  printf '{"version_name": "%s", "version_code": %s, "sha256": "%s", "signer_sha256": %s}\n' \
    "$VERSION" "${APK_VERSION_CODE:?falta APK_VERSION_CODE}" "$(sha256sum "$APK" | cut -d' ' -f1)" \
    "$( [[ -n "${APK_SIGNER_SHA256:-}" ]] && echo "\"$APK_SIGNER_SHA256\"" || echo null )" \
    > "$R/usr/share/mobilelogin/apk.json"
  APK_VERSION="$VERSION"
fi
printf '{"repo": "%s", "version": "%s", "apk_version": "%s"}\n' "$REPO" "$VERSION" "$APK_VERSION" > "$R/usr/share/mobilelogin/project.json"

# Los JSON se crean con printf (permisos según la umask de quien compila): se fijan a 0644.
# apk.json decide qué firma de la app puede vincularse; nadie salvo root debe poder cambiarlo.
chmod 0644 "$R/usr/share/mobilelogin/project.json"
[[ -f "$R/usr/share/mobilelogin/apk.json" ]] && chmod 0644 "$R/usr/share/mobilelogin/apk.json"
# Comprobación: ningún archivo del paquete escribible por otros que no sean su dueño (root).
if find "$R" -path "$R/DEBIAN" -prune -o \( -perm -g+w -o -perm -o+w \) ! -type l -print | grep -q .; then
  echo "Hay archivos escribibles por el grupo o por otros:" >&2
  find "$R" -path "$R/DEBIAN" -prune -o \( -perm -g+w -o -perm -o+w \) ! -type l -print >&2
  exit 1
fi
install -d "$R/DEBIAN"
sed -e "s/@VERSION@/$VERSION/" -e "s/@ARCH@/$ARCH/" -e "s#@REPO@#$REPO#" \
    -e "s/@SIZE@/$(du -sk "$R" | cut -f1)/" packaging/debian/control > "$R/DEBIAN/control"
for s in postinst prerm postrm; do install -m 0755 "packaging/debian/$s" "$R/DEBIAN/$s"; done

OUT="target/mobilelogin_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$R" "$OUT" >/dev/null
echo "$OUT"
