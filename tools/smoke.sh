#!/usr/bin/env bash
# Dev helper: does a fresh debug build map its window within a few seconds?
# Prints "ok" or "HUNG/NO WINDOW" (+ CPU of the main thread). Uses a
# throwaway config and runtime dir, so your real setup is untouched.
set -uo pipefail
cd "$(dirname "$0")/.."
cargo build -q || { echo "build failed"; exit 1; }
cfg=$(mktemp -d); rt=$(mktemp -d); mkdir -p "$cfg/blut"
cp ~/.config/blut/config.toml "$cfg/blut/" 2>/dev/null
PULSE_RUNTIME_PATH=$XDG_RUNTIME_DIR/pulse XDG_CONFIG_HOME=$cfg XDG_RUNTIME_DIR=$rt \
  ./target/debug/blut >/dev/null 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null; rm -rf "$rt" "$cfg"' EXIT
sleep 4
state=$(for w in $(xdotool search --pid $pid 2>/dev/null); do xwininfo -id "$w" | grep -o "IsViewable"; done)
if [ -n "$state" ]; then echo ok; else echo "HUNG/NO WINDOW (cpu $(ps -o %cpu= -p $pid))"; exit 1; fi
