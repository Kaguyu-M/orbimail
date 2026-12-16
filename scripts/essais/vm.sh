#!/bin/bash
# Depuis WSL : installe, ouvre ou retire Orbimail sur une VM de test. Mot de passe dans SSHPASS.
#   vm.sh installer utilisateur@hôte paquet.deb
#   vm.sh ouvrir    utilisateur@hôte port     (jusqu'à la fermeture de l'entrée standard)
#   vm.sh retirer   utilisateur@hôte
set -eo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
OPT="-o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new -o ServerAliveInterval=15"
# sudo lit le mot de passe sur l'entrée standard : il n'apparaît dans aucune ligne de commande
root() { printf '%s\n' "$SSHPASS" | sshpass -e ssh $OPT "$VM" "sudo -S -p '' env DEBIAN_FRONTEND=noninteractive $1"; }
VM=$2
case "$1" in
  installer)
    sshpass -e ssh $OPT "$VM" 'mkdir -p ~/orbimail-essais'
    sshpass -e scp -q $OPT "$3" "$VM:orbimail-essais/orbimail.deb"
    sshpass -e scp -q $OPT "$HERE/distant.sh" "$VM:orbimail-essais/distant.sh"
    sshpass -e scp -q -r $OPT "$HERE/thunderbird" "$VM:orbimail-essais/"
    root 'sh -c "apt-get update -qq && apt-get install -y -qq --no-install-recommends xvfb xauth dbus gnome-keyring webkitgtk-webdriver && apt-get install -y -qq --reinstall ./orbimail-essais/orbimail.deb"' 2>&1 | tail -3
    sshpass -e ssh $OPT "$VM" 'command -v orbimail; . /etc/os-release; echo "$PRETTY_NAME"' ;;
  ouvrir)
    exec sshpass -e ssh $OPT -o ExitOnForwardFailure=yes -L "$3:127.0.0.1:4444" \
      -R 127.0.0.1:1143:127.0.0.1:1143 -R 127.0.0.1:1025:127.0.0.1:1025 -R 127.0.0.1:5232:127.0.0.1:5232 "$VM" 'bash ~/orbimail-essais/distant.sh' ;;
  retirer)
    root 'apt-get purge -y -qq orbimail' 2>&1 | tail -1
    sshpass -e ssh $OPT "$VM" 'rm -rf ~/orbimail-essais; ! command -v orbimail' ;;
  *) echo "usage : voir l'en-tête de $0"; exit 1 ;;
esac
