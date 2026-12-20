#!/usr/bin/env bash
# Controla el móvil simulado en la VM como servicio transitorio de systemd,
# para que siga conectado también en la pantalla de login (sin sesión iniciada).
#   simulador.sh emparejar          empareja el simulador con el usuario actual
#   simulador.sh aprobar|rechazar|ignorar
#   simulador.sh parar
set -euo pipefail
U="$(whoami)"
STATE="$HOME/.local/share/mobilelogin-sim/device.json"

parar() { sudo systemctl stop phone-sim 2>/dev/null || true; sudo systemctl reset-failed phone-sim 2>/dev/null || true; }

case "${1:-}" in
  emparejar)
    parar
    rm -f "$STATE"
    PAY="$(sudo mobilelogin-ctl pair --user "$U" --json)"
    phone-sim --state "$STATE" pair --payload "$PAY" --name "Simulador VM"
    ;;
  aprobar|rechazar|ignorar)
    declare -A MODO=([aprobar]=approve [rechazar]=deny [ignorar]=ignore)
    parar
    sudo systemd-run --quiet --unit=phone-sim --uid="$U" --setenv=HOME="$HOME" \
      /usr/local/bin/phone-sim --state "$STATE" listen --auto "${MODO[$1]}"
    sleep 0.5
    echo "Simulador en modo «$1»: $(systemctl is-active phone-sim)"
    ;;
  parar)
    parar
    echo "Simulador parado."
    ;;
  *)
    echo "Uso: $0 emparejar|aprobar|rechazar|ignorar|parar" >&2
    exit 2
    ;;
esac
