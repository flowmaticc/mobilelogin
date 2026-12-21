#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Construye el paquete .rpm de MobileLogin (Fedora, RHEL y derivadas, openSUSE).
#   VERSION=0.3.1 REPO=propietario/repositorio packaging/build-rpm.sh
# Requiere: cargo, gcc, cabeceras de PAM y SQLite, rpmbuild. Se puede construir en Ubuntu.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)}"
REPO="${REPO:-flowmaticc/mobilelogin}"
ARCH="$(uname -m)"
CARGO="${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}"

"$CARGO" build --release --locked -p mobilelogind -p mobilelogin-ctl
mkdir -p target
gcc -O2 -Wall -Wextra -Werror -fPIC -shared -o target/pam_mobilelogin.so pam/pam_mobilelogin.c -lpam

TOP="$PWD/target/rpm"
STAGE="$TOP/stage"
rm -rf "$TOP"
mkdir -p "$TOP"/{BUILD,RPMS,SPECS,SOURCES,SRPMS}
VERSION="$VERSION" REPO="$REPO" packaging/stage.sh "$STAGE" /usr/lib64/security
# Lista de archivos: todos los del paquete (los directorios propios, con %dir).
( cd "$STAGE" && find . -type f | sed 's|^\.||' | sort ) > "$TOP/files.list"
echo "%dir /usr/lib/mobilelogin" >> "$TOP/files.list"
echo "%dir /usr/share/mobilelogin" >> "$TOP/files.list"

cat > "$TOP/SPECS/mobilelogin.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
Name:           mobilelogin
Version:        $VERSION
Release:        1
Summary:        Inicia sesión en Linux aprobando con la huella en tu móvil Android
License:        Apache-2.0
URL:            https://github.com/$REPO
BuildArch:      $ARCH
Requires:       openssl, curl, python3, systemd, pam
Recommends:     avahi, python3-gobject, gtk4, libadwaita, polkit

%description
MobileLogin convierte tu móvil Android en la llave de tu ordenador: para entrar,
desbloquear, usar sudo o SSH, el móvil te pide la huella y firma la aprobación con
una clave guardada en su chip seguro. Tu contraseña no se guarda en ningún sitio y
sigue funcionando siempre (salvo donde elijas «contraseña y móvil»). Sin cuentas ni
servicios en la nube: el móvil habla directamente con el equipo por la red local.

%install
cp -a "$STAGE"/. %{buildroot}/

%post
/usr/lib/mobilelogin/post-install

%preun
# Solo al desinstalar (no al actualizar): todo vuelve a como estaba.
if [ \$1 -eq 0 ]; then /usr/lib/mobilelogin/pre-remove; fi

%postun
systemctl daemon-reload >/dev/null 2>&1 || :

%files -f $TOP/files.list
SPEC

rpmbuild --quiet --define "_topdir $TOP" -bb "$TOP/SPECS/mobilelogin.spec"
OUT="$(ls "$TOP"/RPMS/*/mobilelogin-"$VERSION"-1.*.rpm)"
cp "$OUT" target/
echo "target/$(basename "$OUT")"
