#!/usr/bin/env python3
"""Draws Halyard's icon, two signal pennants on a halyard, into assets/. Needs Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "assets"
TOP, BOTTOM = (24, 52, 66), (12, 27, 36)
TEAL, PALE = (88, 199, 190), (232, 240, 241)
BIG = 2048


def draw(margin):
    """The icon at BIG pixels; `margin` is the clear edge macOS expects."""
    fill = Image.new("RGB", (1, BIG))
    for y in range(BIG):
        t = y / (BIG - 1)
        fill.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    m = round(BIG * margin)
    side = BIG - 2 * m
    mask = Image.new("L", (BIG, BIG), 0)
    ImageDraw.Draw(mask).rounded_rectangle((m, m, BIG - m, BIG - m), radius=round(side * 0.225), fill=255)
    im = Image.new("RGBA", (BIG, BIG), (0, 0, 0, 0))
    im.paste(fill.resize((BIG, BIG)), (0, 0), mask)
    d = ImageDraw.Draw(im)
    p = lambda x, y: (m + side * x, m + side * y)
    d.polygon([p(0.33, 0.21), p(0.79, 0.355), p(0.33, 0.50)], fill=TEAL)
    d.polygon([p(0.33, 0.56), p(0.62, 0.65), p(0.33, 0.74)], fill=PALE)
    d.rounded_rectangle((*p(0.27, 0.15), *p(0.315, 0.85)), radius=side * 0.0225, fill=PALE)
    return im


full, mac = draw(0.02), draw(0.098)
OUT.mkdir(exist_ok=True)
for n in (32, 48, 64, 128, 256, 512):
    full.resize((n, n), Image.LANCZOS).save(OUT / f"halyard-{n}.png")
full.resize((256, 256), Image.LANCZOS).save(OUT / "halyard.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
mac.resize((1024, 1024), Image.LANCZOS).save(OUT / "halyard.icns")
