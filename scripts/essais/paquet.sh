#!/bin/bash
# Fabrique le paquet .deb dans WSL (Debian), à partir des fichiers actuels du projet, validés ou non.
# Dernière ligne affichée : le chemin du paquet.
set -eo pipefail
SRC=$(cd "$(dirname "$0")/../.." && pwd)
W=$HOME/orbimail-essais
mkdir -p "$W"
cd "$W"
rm -rf src src-tauri/src src-tauri/target/release/bundle static scripts
# dates des fichiers gardées : cargo ne recompile que ce qui a changé
tar -C "$SRC" --exclude=./node_modules --exclude=./src-tauri/target --exclude=./.git --exclude=./build --exclude=./.svelte-kit --exclude=./essais-resultats -cf - . | tar -xf -
cmp -s package-lock.json .lock-installe || { npm ci --no-audit --no-fund >&2; cp package-lock.json .lock-installe; }
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
npm run tauri build -- --bundles deb >&2
ls "$W"/src-tauri/target/release/bundle/deb/*.deb
