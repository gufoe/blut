#!/usr/bin/env bash
# Dev helper: run the debug build in an isolated instance, optionally drive
# it with xdotool, and save a screenshot.
#   tools/shot.sh OUT.png [xdotool args...]   (WIN in args = the blut window id)
# Env: BLUT_SIZE=WxH floats the window in i3 at that size (physical px).
#      BLUT_THEME=light|dark|system temporarily overrides the theme via a
# throwaway config dir (your real config is never touched).
#      BLUT_SELECT=AA:BB:.. opens that device's details (no clicks on real devices).
#      BLUT_DEMO=1 shows made-up devices instead of yours (see src/demo.rs).
set -euo pipefail
out=${1:?usage: shot.sh OUT.png [xdotool args]}; shift || true
rt=$(mktemp -d); cfg=$(mktemp -d)
mkdir -p "$cfg/blut"
[ -f ~/.config/blut/config.toml ] && cp ~/.config/blut/config.toml "$cfg/blut/"
if [ -n "${BLUT_THEME:-}" ]; then
  sed -i '/^theme *=/d' "$cfg/blut/config.toml" 2>/dev/null || true
  sed -i "1i theme = \"$BLUT_THEME\"" "$cfg/blut/config.toml" 2>/dev/null || echo "theme = \"$BLUT_THEME\"" > "$cfg/blut/config.toml"
fi
BLUT_SELECT=${BLUT_SELECT:-} BLUT_DEMO=${BLUT_DEMO:-} PULSE_RUNTIME_PATH=$XDG_RUNTIME_DIR/pulse XDG_RUNTIME_DIR=$rt XDG_CONFIG_HOME=$cfg "$(dirname "$0")/../target/debug/blut" >/dev/null 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null; rm -rf "$rt" "$cfg"' EXIT
win=
for _ in $(seq 50); do
  win=$(xdotool search --pid $pid 2>/dev/null | tail -1 || true)
  [ -n "$win" ] && xwininfo -id "$win" 2>/dev/null | grep -q IsViewable && break || true
  sleep 0.2
done
if [ -n "${BLUT_SIZE:-}" ]; then
  i3-msg -q "[id=$win] floating enable, resize set ${BLUT_SIZE%x*} px ${BLUT_SIZE#*x} px, move position center"
fi
sleep 1.5
if [ $# -gt 0 ]; then xdotool windowactivate --sync "$win" 2>/dev/null || true; xdotool "${@//WIN/$win}"; sleep 1; fi
import -window "$win" "$out"
echo "$out"
