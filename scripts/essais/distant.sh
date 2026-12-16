#!/bin/bash
# Sur la VM : session graphique invisible, trousseau vide et dossiers jetables, puis WebKitWebDriver.
# S'arrête et nettoie dès que l'entrée standard se ferme. Le bureau et le trousseau de la VM ne servent pas.
if [ "$1" = "dedans" ]; then
  printf essais | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  exec xvfb-run -a -s "-screen 0 1360x840x24" WebKitWebDriver --port=4444
fi
D=$(mktemp -d /tmp/orbimail-essais.XXXXXX)
mkdir -p "$D"/{data,config,cache,run}; chmod 700 "$D/run"
export XDG_DATA_HOME=$D/data XDG_CONFIG_HOME=$D/config XDG_CACHE_HOME=$D/cache XDG_RUNTIME_DIR=$D/run
export ORBIMAIL_THUNDERBIRD_DIR=$HOME/orbimail-essais/thunderbird
export ORBIMAIL_CONFIG_DIR=$D/orbimail ORBIMAIL_LOG=info GDK_BACKEND=x11 TAURI_WEBVIEW_AUTOMATION=true
unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS
setsid dbus-run-session -- bash "$0" dedans >"$D/journal" 2>&1 </dev/null &
P=$!
cat >/dev/null
cat "$D/journal"
kill -TERM -- -$P 2>/dev/null; sleep 1; kill -KILL -- -$P 2>/dev/null
rm -rf "$D"
