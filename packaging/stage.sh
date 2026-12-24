#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Coloca en RAÍZ todos los archivos de MobileLogin, igual para .deb y .rpm.
#   packaging/stage.sh RAÍZ DIR_MÓDULOS_PAM
# Variables: VERSION, REPO y, opcionales, APK, APK_VERSION_CODE, APK_SIGNER_SHA256.
# Requiere target/release/{mobilelogind,mobilelogin-ctl} y target/pam_mobilelogin.so.
set -euo pipefail
cd "$(dirname "$0")/.."
R="${1:?raíz}"; PAMDIR="${2:?directorio de módulos PAM}"
# Se va a borrar RAÍZ entera: nunca la raíz del sistema ni una ruta vacía o relativa a la actual.
case "$R" in ""|/|.|..|./|../) echo "RAÍZ no válida: $R" >&2; exit 1 ;; esac
: "${VERSION:?}" "${REPO:?}"
rm -rf "$R"
install -D -m 0755 target/release/mobilelogind            "$R/usr/sbin/mobilelogind"
install -D -m 0755 target/release/mobilelogin-ctl         "$R/usr/sbin/mobilelogin-ctl"
install -D -m 0644 target/pam_mobilelogin.so              "$R$PAMDIR/pam_mobilelogin.so"
for s in mobilelogin-gdm mobilelogin-mdns mobilelogin-credentials mobilelogin-update mobilelogin-firewall; do
  install -D -m 0755 "packaging/$s" "$R/usr/sbin/$s"
done
for s in post-install pre-remove; do
  install -D -m 0755 "packaging/lib/$s" "$R/usr/lib/mobilelogin/$s"
done
install -D -m 0644 packaging/mobilelogin-update.timer     "$R/usr/lib/systemd/system/mobilelogin-update.timer"
for u in mobilelogind mobilelogin-mdns mobilelogin-credentials mobilelogin-update; do
  install -D -m 0644 "packaging/$u.service" "$R/usr/lib/systemd/system/$u.service"
done
# Escritorio (sin efecto en servidores: solo se usan si hay GNOME).
install -D -m 0755 gui/mobilelogin-settings               "$R/usr/bin/mobilelogin-settings"
install -D -m 0755 gui/mobilelogin-badge                  "$R/usr/bin/mobilelogin-badge"
install -D -m 0644 gui/org.mobilelogin.Badge.desktop      "$R/etc/xdg/autostart/org.mobilelogin.Badge.desktop"
install -D -m 0644 gui/org.mobilelogin.Settings.desktop   "$R/usr/share/applications/org.mobilelogin.Settings.desktop"
install -D -m 0644 gui/org.mobilelogin.Settings.svg       "$R/usr/share/icons/hicolor/scalable/apps/org.mobilelogin.Settings.svg"
install -D -m 0644 packaging/org.mobilelogin.policy       "$R/usr/share/polkit-1/actions/org.mobilelogin.policy"
install -D -m 0644 packaging/org.mobilelogin.credentials.conf "$R/usr/share/dbus-1/system.d/org.mobilelogin.credentials.conf"
install -D -m 0644 packaging/clave-actualizaciones.pem    "$R/usr/share/mobilelogin/clave-actualizaciones.pem"
install -D -m 0644 packaging/selinux/mobilelogin.cil      "$R/usr/share/mobilelogin/selinux/mobilelogin.cil"
install -D -m 0644 LICENSE                                "$R/usr/share/doc/mobilelogin/copyright"
# APK de esta misma versión (la publicación la compila antes): el PC se la ofrece al móvil.
APK_VERSION=""
if [[ -n "${APK:-}" ]]; then
  install -D -m 0644 "$APK" "$R/usr/share/mobilelogin/MobileLogin.apk"
  # APK_SIGNER_SHA256: huella del certificado de firma; el PC solo vinculará apps firmadas así.
  # MIN_APP_VERSION_CODE (opcional): versión de la app por debajo de la cual el móvil no puede aprobar.
  printf '{"version_name": "%s", "version_code": %s, "sha256": "%s", "signer_sha256": %s, "min_app_version_code": %s}\n' \
    "$VERSION" "${APK_VERSION_CODE:?falta APK_VERSION_CODE}" "$(sha256sum "$APK" | cut -d' ' -f1)" \
    "$( [[ -n "${APK_SIGNER_SHA256:-}" ]] && echo "\"$APK_SIGNER_SHA256\"" || echo null )" \
    "${MIN_APP_VERSION_CODE:-null}" \
    > "$R/usr/share/mobilelogin/apk.json"
  APK_VERSION="$VERSION"
fi
printf '{"repo": "%s", "version": "%s", "apk_version": "%s"}\n' "$REPO" "$VERSION" "$APK_VERSION" > "$R/usr/share/mobilelogin/project.json"
# Los JSON se crean con printf (permisos según la umask de quien compila): se fijan a 0644.
# apk.json decide qué firma de la app puede vincularse; nadie salvo root debe poder cambiarlo.
chmod 0644 "$R/usr/share/mobilelogin/project.json"
[[ -f "$R/usr/share/mobilelogin/apk.json" ]] && chmod 0644 "$R/usr/share/mobilelogin/apk.json"
# Ningún archivo del paquete escribible por otros que no sean su dueño (root).
if find "$R" \( -perm -g+w -o -perm -o+w \) ! -type l -print | grep -q .; then
  echo "Hay archivos escribibles por el grupo o por otros:" >&2
  find "$R" \( -perm -g+w -o -perm -o+w \) ! -type l -print >&2
  exit 1
fi
