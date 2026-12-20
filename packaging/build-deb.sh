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
install -D -m 0644 target/pam_mobilelogin.so              "$R/usr/lib/$MULTIARCH/security/pam_mobilelogin.so"
install -D -m 0755 gui/mobilelogin-settings               "$R/usr/bin/mobilelogin-settings"
install -D -m 0644 gui/org.mobilelogin.Settings.desktop   "$R/usr/share/applications/org.mobilelogin.Settings.desktop"
install -D -m 0644 packaging/pam.d/gdm-ovirtcred          "$R/usr/share/mobilelogin/gdm-ovirtcred"
install -D -m 0644 packaging/org.mobilelogin.policy       "$R/usr/share/polkit-1/actions/org.mobilelogin.policy"
install -D -m 0644 packaging/org.mobilelogin.credentials.conf "$R/usr/share/dbus-1/system.d/org.mobilelogin.credentials.conf"
for u in mobilelogind mobilelogin-mdns mobilelogin-credentials; do
  install -D -m 0644 "packaging/$u.service" "$R/usr/lib/systemd/system/$u.service"
done
install -D -m 0644 LICENSE "$R/usr/share/doc/mobilelogin/copyright"
printf '{"repo": "%s", "version": "%s"}\n' "$REPO" "$VERSION" > "$R/usr/share/mobilelogin/project.json"

install -d "$R/DEBIAN"
sed -e "s/@VERSION@/$VERSION/" -e "s/@ARCH@/$ARCH/" -e "s#@REPO@#$REPO#" \
    -e "s/@SIZE@/$(du -sk "$R" | cut -f1)/" packaging/debian/control > "$R/DEBIAN/control"
for s in postinst prerm postrm; do install -m 0755 "packaging/debian/$s" "$R/DEBIAN/$s"; done

OUT="target/mobilelogin_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$R" "$OUT" >/dev/null
echo "$OUT"
