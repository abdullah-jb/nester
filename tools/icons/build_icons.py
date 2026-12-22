#!/usr/bin/env python3
"""Regenerate the Nester icon files from the SVG sources.

Sources (hand-edited):
    crates/nest-app/assets/icon/nester-logo.svg        full logo, used for 32 px and up
    crates/nest-app/assets/icon/nester-logo-small.svg  simplified logo for 16 to 24 px

Outputs (committed, do not edit by hand):
    crates/nest-app/assets/icon/png/nester-<size>.png  one PNG per size
    crates/nest-app/assets/icon/nester.ico             multi-size Windows icon (exe resource)
    crates/nest-app/assets/icon/preview.png            all sizes on light and dark backgrounds

Requirements: the `resvg` command (`cargo install resvg`) and Pillow (`pip install pillow`).
Usage, from the repository root:  python tools/icons/build_icons.py
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ICON_DIR = ROOT / "crates" / "nest-app" / "assets" / "icon"
FULL_SVG = ICON_DIR / "nester-logo.svg"
SMALL_SVG = ICON_DIR / "nester-logo-small.svg"
PNG_DIR = ICON_DIR / "png"

# Sizes Windows asks for at 100-200 % scaling (shell, taskbar, Alt+Tab, Explorer views).
ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
PNG_SIZES = sorted(set(ICO_SIZES + [512, 1024]))
SMALL_MAX = 24


def render(svg: Path, size: int, out: Path) -> None:
    subprocess.run(
        ["resvg", "--width", str(size), "--height", str(size), str(svg), str(out)],
        check=True,
    )


def main() -> int:
    if shutil.which("resvg") is None:
        print("error: `resvg` not found; install it with `cargo install resvg`", file=sys.stderr)
        return 1
    PNG_DIR.mkdir(parents=True, exist_ok=True)

    images: dict[int, Image.Image] = {}
    for size in PNG_SIZES:
        out = PNG_DIR / f"nester-{size}.png"
        render(SMALL_SVG if size <= SMALL_MAX else FULL_SVG, size, out)
        images[size] = Image.open(out).convert("RGBA")

    # Each ICO entry is the hand-tuned render for that size, not a downscale of 256 px.
    largest = images[ICO_SIZES[-1]]
    largest.save(
        ICON_DIR / "nester.ico",
        format="ICO",
        sizes=[(s, s) for s in ICO_SIZES],
        append_images=[images[s] for s in ICO_SIZES[:-1]],
    )

    # Preview sheet: every ICO size at 1:1 on a light and a dark strip, plus the 256 px logo.
    pad = 16
    strip_w = sum(ICO_SIZES[:-1]) + pad * len(ICO_SIZES)
    width = max(strip_w, 256 + 2 * pad) + 256 + pad
    height = 2 * (128 + 2 * pad)
    sheet = Image.new("RGBA", (width, height), (255, 255, 255, 255))
    dark = Image.new("RGBA", (width, height // 2), (32, 32, 32, 255))
    sheet.paste(dark, (0, height // 2))
    for row in range(2):
        x = pad
        y_mid = row * (height // 2) + height // 4
        for s in ICO_SIZES[:-1]:
            sheet.alpha_composite(images[s], (x, y_mid - s // 2))
            x += s + pad
    big = images[256]
    sheet.alpha_composite(big, (width - 256 - pad, (height - 256) // 2))
    sheet.convert("RGB").save(ICON_DIR / "preview.png")
    print(f"wrote {len(PNG_SIZES)} PNGs, nester.ico and preview.png to {ICON_DIR}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
