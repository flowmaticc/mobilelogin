#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Construye el paquete .deb de MobileLogin (Debian, Ubuntu y derivadas).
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
VERSION="$VERSION" REPO="$REPO" packaging/stage.sh "$R" "/usr/lib/$MULTIARCH/security"
install -d "$R/DEBIAN"
sed -e "s/@VERSION@/$VERSION/" -e "s/@ARCH@/$ARCH/" -e "s#@REPO@#$REPO#" \
    -e "s/@SIZE@/$(du -sk "$R" | cut -f1)/" packaging/debian/control > "$R/DEBIAN/control"
for s in postinst prerm postrm; do install -m 0755 "packaging/debian/$s" "$R/DEBIAN/$s"; done

OUT="target/mobilelogin_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$R" "$OUT" >/dev/null
echo "$OUT"
