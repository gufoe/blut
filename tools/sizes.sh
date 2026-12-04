#!/usr/bin/env bash
# Screenshot blut at several window sizes and combine them into one sheet.
#   tools/sizes.sh OUT.png [WxH ...]   (physical px; default: tiny → full HD)
# Extra env (BLUT_THEME, ...) is passed to shot.sh. CLICK="x y" clicks first.
set -euo pipefail
here=$(dirname "$0"); out=${1:?usage: sizes.sh OUT.png [WxH...]}; shift || true
sizes=("$@"); [ ${#sizes[@]} -eq 0 ] && sizes=(640x700 900x900 1300x1000 1900x1100 3000x1700)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
for s in "${sizes[@]}"; do
  args=(); [ -n "${CLICK:-}" ] && args=(mousemove --window WIN ${CLICK} click 1)
  BLUT_SIZE=$s "$here/shot.sh" "$tmp/$s.png" "${args[@]}" >/dev/null
done
montage -label '%f' -font DejaVu-Sans -pointsize 28 "$tmp"/*.png -tile ${TILE:-3x} -geometry 'x800+16+16' -background '#777' "$out"
echo "$out"
