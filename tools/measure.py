#!/usr/bin/env python3
"""Measure the vertical extent of boxes in a screenshot, one column at a time.

    tools/measure.py IMG X [X ...]       env Y0/Y1 limit the scanned rows (default 0..250)

For each X, prints the first and last row whose colour differs from the
background (sampled at the top of that column). Handy to check that controls
placed side by side really have the same height.
"""
import os
import sys

from PIL import Image

img = Image.open(sys.argv[1]).convert("RGB")
y0, y1 = int(os.environ.get("Y0", 0)), min(img.height, int(os.environ.get("Y1", 250)))
for x in map(int, sys.argv[2:]):
    bg = img.getpixel((x, 2))
    rows = [
        y for y in range(y0, y1)
        if sum(abs(a - b) for a, b in zip(img.getpixel((x, y)), bg)) > 12
    ]
    print(f"x={x}: top={rows[0] if rows else None} bottom={rows[-1] if rows else None}")
