#!/usr/bin/env bash
# Prueba MobileLogin en una distribución, en una VM desechable SIN escritorio (imagen «cloud»):
# arranca la imagen con QEMU/KVM, compila el proyecto dentro, construye e instala el paquete (.deb o .rpm),
# comprueba el servicio (y SELinux), recorre «mobilelogin-gdm» y pasa las pruebas de PAM.
#   scripts/distros/probar-distro.sh debian13|ubuntu2604|fedora44|opensuse|arch [IMAGEN.qcow2]
# Todo va al disco indicado por ML_DISTROS_DIR (por defecto /mnt/wd-red-1tb/MobileLogin-Distros): disco en capa
# sobre la imagen (12 GB como máximo, fino), que se BORRA al terminar. Compila dentro de la VM, no aquí.
set -uo pipefail
cd "$(dirname "$0")/../.."
NAME="${1:?distribución: debian13 | ubuntu2604 | fedora44 | opensuse}"
W="${ML_DISTROS_DIR:-/mnt/wd-red-1tb/MobileLogin-Distros}"
IMG="${2:-$W/img/$NAME.qcow2}"
[[ -f "$IMG" ]] || { echo "falta la imagen $IMG"; exit 2; }
PORT=$((2300 + RANDOM % 200))
case "$NAME" in
  debian*|ubuntu*) FAM=deb ;;
  fedora*|rhel*|rocky*|alma*) FAM=rpm ;;
  opensuse*|suse*) FAM=suse ;;
  arch*) FAM=arch ;;   # sin paquete: se compila y se pasan las pruebas de PAM (Arch no tiene .deb ni .rpm de MobileLogin)
  *) echo "familia desconocida: $NAME"; exit 2 ;;
esac
mkdir -p "$W/run/$NAME"; R="$W/run/$NAME"
[[ -f "$W/key" ]] || ssh-keygen -q -t ed25519 -N '' -f "$W/key"
cat > "$R/user-data" <<UD
#cloud-config
users:
  - name: probador
    sudo: ALL=(ALL) NOPASSWD:ALL
    shell: /bin/bash
    ssh_authorized_keys:
      - $(cat "$W/key.pub")
ssh_pwauth: false
UD
printf 'instance-id: %s\nlocal-hostname: %s\n' "$NAME-$$" "$NAME" > "$R/meta-data"
xorriso -as mkisofs -quiet -o "$R/seed.iso" -V cidata -J -r "$R/user-data" "$R/meta-data" 2>/dev/null
rm -f "$R/disk.qcow2"
qemu-img create -q -f qcow2 -b "$IMG" -F qcow2 "$R/disk.qcow2" 12G
qemu-system-x86_64 -enable-kvm -cpu host -m 3072 -smp 4 \
  -drive file="$R/disk.qcow2",if=virtio -drive file="$R/seed.iso",format=raw,if=virtio \
  -netdev user,id=n0,hostfwd=tcp:127.0.0.1:$PORT-:22 -device virtio-net-pci,netdev=n0 \
  -display none -serial file:"$R/serial.log" -daemonize -pidfile "$R/qemu.pid"
limpiar() {
  [[ -f "$R/qemu.pid" ]] && kill "$(cat "$R/qemu.pid")" 2>/dev/null
  sleep 2; rm -f "$R/disk.qcow2" "$R/seed.iso"
  echo "(VM apagada y disco de la prueba borrado)"
}
trap limpiar EXIT
SSH=(ssh -i "$W/key" -p $PORT -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=5 probador@127.0.0.1)
echo "== $NAME: esperando a que arranque la VM…"
for i in $(seq 1 90); do "${SSH[@]}" true 2>/dev/null && break; sleep 4; done
"${SSH[@]}" true 2>/dev/null || { echo "la VM no arrancó"; tail -5 "$R/serial.log"; exit 1; }
"${SSH[@]}" 'cat /etc/os-release | grep -E "^PRETTY_NAME"; df -h / | tail -1'
echo "== código fuente a la VM"
tar cf - crates pam Cargo.toml Cargo.lock packaging scripts gui install.sh LICENSE 2>/dev/null | "${SSH[@]}" 'rm -rf ~/ml && mkdir ~/ml && tar xf - -C ~/ml 2>/dev/null'
if [[ $FAM == deb ]]; then
  DEPS='sudo apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq build-essential pkg-config libpam0g-dev libsqlite3-dev curl ca-certificates pamtester openssl python3 python3-gi gir1.2-adw-1 xz-utils >/dev/null'
elif [[ $FAM == arch ]]; then
  # pamtester solo está en el AUR: se usa el sustituto mínimo de pamtester-mini.c.
  DEPS='sudo pacman -Syu --noconfirm --needed base-devel pam sqlite curl openssl python >/dev/null 2>&1; (cd ~/ml && sudo gcc -O1 -o /usr/local/bin/pamtester scripts/distros/pamtester-mini.c -lpam); true'
elif [[ $FAM == suse ]]; then
  # openSUSE no trae pamtester: se usa el sustituto mínimo de pamtester-mini.c (compilado en la VM).
  DEPS='sudo zypper -n -q install gcc make pam-devel sqlite3-devel curl openssl python3 python3-gobject rpm-build tar gzip >/dev/null; command -v pamtester >/dev/null || sudo zypper -n -q install pamtester >/dev/null 2>&1 || (cd ~/ml && sudo gcc -O1 -o /usr/local/bin/pamtester scripts/distros/pamtester-mini.c -lpam); true'
else
  DEPS='sudo dnf install -y -q gcc make pam-devel sqlite-devel curl openssl python3 python3-gobject libadwaita rpm-build pamtester policycoreutils selinux-policy audit >/dev/null'
fi
echo "== dependencias y Rust"
"${SSH[@]}" "$DEPS && curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null 2>&1; ~/.cargo/bin/rustc --version" 2>&1 | tail -3
if [[ $FAM == arch ]]; then
  echo "== compilar (Arch no tiene paquete de MobileLogin)"
  "${SSH[@]}" ". ~/.cargo/env; cd ~/ml && cargo build --workspace 2>&1 | tail -1; gcc -O2 -Wall -Wextra -Werror -fPIC -shared -o /tmp/pam_mobilelogin.so pam/pam_mobilelogin.c -lpam && echo 'el módulo PAM compila en Arch'" 2>&1 | tail -3
else
echo "== compilar y construir el paquete"
if [[ $FAM == deb ]]; then PK='packaging/build-deb.sh'; else PK='packaging/build-rpm.sh'; fi   # suse y rpm usan el mismo
"${SSH[@]}" ". ~/.cargo/env; cd ~/ml && VERSION=9.9.9 REPO=test/repo $PK 2>&1 | tail -3; cargo build --workspace 2>&1 | tail -1" 2>&1 | tail -6
echo "== instalar el paquete"
if [[ $FAM == deb ]]; then
  "${SSH[@]}" 'cd ~/ml && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends ./target/mobilelogin_9.9.9_*.deb 2>&1 | tail -3'
elif [[ $FAM == suse ]]; then
  "${SSH[@]}" 'cd ~/ml && sudo zypper -n -q install --no-recommends --allow-unsigned-rpm $(ls target/rpm/RPMS/*/*.rpm | head -n1) 2>&1 | tail -3'
else
  "${SSH[@]}" 'cd ~/ml && sudo dnf install -y -q --setopt=install_weak_deps=False $(ls target/rpm/RPMS/*/*.rpm | head -n1) 2>&1 | tail -3'
fi
echo "== servicio y estado"
"${SSH[@]}" 'sleep 8; echo "mobilelogin-mdns: $(systemctl is-active mobilelogin-mdns) ($(command -v avahi-daemon >/dev/null && echo con avahi || echo sin avahi)); $(journalctl -u mobilelogin-mdns -n 1 --no-pager -o cat 2>/dev/null | cut -c1-110)"; systemctl is-active mobilelogind; sudo /usr/sbin/mobilelogin-ctl info --json | head -c 90; echo; sudo mobilelogin-gdm status-all; getenforce 2>/dev/null; sudo ausearch -m avc -ts boot 2>/dev/null | grep -c mobilelogin | sed "s/^/avisos SELinux de mobilelogin: /"'
echo "== mobilelogin-gdm: sudo y ssh, de ida y vuelta"
"${SSH[@]}" 'set -e; sudo mobilelogin-gdm on all >/dev/null 2>&1 || true; sudo mobilelogin-gdm status-all; sudo mobilelogin-gdm strict sudo 2>&1 | tail -3; sudo -n true && echo "sudo sigue funcionando sin móvil? (esperado: NO si strict)" ; ' 2>&1 | tail -8
echo "(con strict activo y sin móvil, sudo debe fallar; se restaura con pre-remove)"
echo "== diag"
"${SSH[@]}" 'sudo mobilelogin-gdm diag 2>&1 | head -12'
echo "== desinstalar: no debe quedar ninguna línea de MobileLogin en PAM"
case $FAM in
  deb) "${SSH[@]}" 'sudo apt-get remove -y -qq mobilelogin >/dev/null 2>&1' ;;
  suse) "${SSH[@]}" 'sudo zypper -n -q remove mobilelogin >/dev/null 2>&1' ;;
  *) "${SSH[@]}" 'sudo dnf remove -y -q mobilelogin >/dev/null 2>&1' ;;
esac
"${SSH[@]}" 'sudo grep -rEc "^[[:blank:]]*[^#[:blank:]].*pam_mobilelogin" /etc/pam.d | awk -F: "{s+=\$2} END{print \"líneas PAM de MobileLogin tras desinstalar: \" s+0}"; sudo -n true && echo "sudo funciona tras desinstalar"'
fi
echo "== pruebas de PAM con el móvil simulado"
for t in prueba-pam.sh prueba-gdm-pam.sh prueba-pam-fallos.sh; do
  echo "-- $t"
  "${SSH[@]}" ". ~/.cargo/env; cd ~/ml && sudo -n env PATH=\$PATH:/usr/local/bin:/usr/sbin:/sbin B=\$HOME/ml/target/debug timeout 600 bash scripts/$t > /tmp/$t.log 2>&1; echo \"código de salida: \$?\"; grep -E 'FALLA|TODO CORRECTO|HAY FALLOS|falta|^OK' /tmp/$t.log | awk '/^OK/{ok++; next} {print} END{print ok+0 \" comprobaciones OK\"}'; grep -qE '^OK' /tmp/$t.log || tail -8 /tmp/$t.log"
done
