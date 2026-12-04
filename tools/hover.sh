#!/usr/bin/env bash
# Dev helper: hover a point and grab N frames of a strip, to catch flicker.
#   tools/hover.sh OUT.png X Y [N=10]   (window floated at 1300x1000, physical px)
set -euo pipefail
out=$1 x=$2 y=$3 n=${4:-10}
cd "$(dirname "$0")/.."
rt=$(mktemp -d); cfg=$(mktemp -d); tmp=$(mktemp -d); mkdir -p "$cfg/blut"
cp ~/.config/blut/config.toml "$cfg/blut/" 2>/dev/null || true
PULSE_RUNTIME_PATH=$XDG_RUNTIME_DIR/pulse XDG_CONFIG_HOME=$cfg XDG_RUNTIME_DIR=$rt ./target/debug/blut >/dev/null 2>&1 & pid=$!
trap 'kill $pid 2>/dev/null; rm -rf "$rt" "$cfg" "$tmp"' EXIT
for _ in $(seq 50); do
  win=$(xdotool search --pid $pid 2>/dev/null | tail -1 || true)
  [ -n "$win" ] && xwininfo -id "$win" 2>/dev/null | grep -q IsViewable && break || true
  sleep 0.2
done
i3-msg -q "[id=$win] floating enable, resize set 1300 px 1000 px, move position center"
sleep 1.5
xdotool mousemove --window "$win" $((x-5)) "$y"; sleep 0.2; xdotool mousemove --window "$win" "$x" "$y"
sleep 1.2
for i in $(seq -w "$n"); do import -window "$win" -crop "1300x90+0+$((y-45))" "$tmp/$i.png"; sleep 0.12; done
montage "$tmp"/*.png -tile 1x -geometry +0+3 -background '#f0f' "$out"
echo "$out"
