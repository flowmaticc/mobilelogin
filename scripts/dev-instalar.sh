#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# DESARROLLO: construye el .deb desde el código e instálalo en esta máquina (o en una VM
# de pruebas), igual que lo haría un usuario. Instala también el móvil simulado.
#   scripts/dev-instalar.sh
#   ADVERTISE=192.0.2.10 scripts/dev-instalar.sh   # VM tras un túnel: IP del anfitrión en el QR
set -euo pipefail
cd "$(dirname "$0")/.."

DEB="$(packaging/build-deb.sh | tail -n1)"
"${CARGO:-$HOME/.cargo/bin/cargo}" build --release -q -p phone-sim
sudo install -m 0755 target/release/phone-sim /usr/local/bin/phone-sim
sudo install -m 0644 packaging/pam.d/mobilelogin-test /etc/pam.d/mobilelogin-test

# Restos de versiones de desarrollo anteriores instaladas en /usr/local.
sudo rm -f /usr/local/sbin/mobilelogind /usr/local/sbin/mobilelogin-ctl /usr/local/sbin/mobilelogin-gdm \
  /usr/local/sbin/mobilelogin-mdns /usr/local/sbin/mobilelogin-credentials /usr/local/bin/mobilelogin-settings \
  /usr/local/share/applications/org.mobilelogin.Settings.desktop /etc/systemd/system/mobilelogind.service \
  /etc/systemd/system/mobilelogin-mdns.service /etc/systemd/system/mobilelogin-credentials.service \
  /usr/share/dbus-1/system.d/org.mobilelogin.credentials.conf.dpkg-tmp
sudo rm -rf /usr/local/share/mobilelogin

if [[ -n "${ADVERTISE:-}" ]]; then
  sudo mkdir -p /etc/systemd/system/mobilelogind.service.d
  printf '[Service]\nExecStart=\nExecStart=/usr/sbin/mobilelogind --db /var/lib/mobilelogin/db.sqlite --listen 127.0.0.1:47200 --advertise %s\n' "$ADVERTISE" \
    | sudo tee /etc/systemd/system/mobilelogind.service.d/10-vm.conf >/dev/null
fi

sudo apt-get install -y -q --reinstall "./$DEB" >/dev/null
echo "Instalado $DEB · servicio: $(systemctl is-active mobilelogind) · GDM: $(mobilelogin-gdm status)"
