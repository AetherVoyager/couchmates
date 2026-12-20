"""Draws the Couchmates logo and writes every icon the app uses.

    python tool/make_logo.py          # from app/ui

The logo ("couch cradle", chosen 2026-12-19): a flat sofa seen from the front,
holding a play button, in the periwinkle accent on an indigo-black tile. One
colour, no gradient. The same shapes live in lib/widgets/couch_mark.dart and
hub/ui/src/layout.rs; change all three together.
Drawn at 4x and scaled down, so edges stay smooth. Writes assets/couchmates.png
(in-app), assets/couchmates_foreground.png (Android adaptive foreground),
windows/runner/resources/app_icon.ico and the Android launcher PNGs.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
S = 4096  # drawing canvas
TILE = (20, 18, 42)
MARK = (124, 156, 255)

# The mark on a 100-unit square: (x0, y0, x1, y1, radius) boxes and the play triangle.
BOXES = [
    (8, 34, 22, 74, 3),  # left arm
    (78, 34, 92, 74, 3),  # right arm
    (8, 60, 92, 74, 3),  # seat
    (15, 70, 23, 82, 1),  # legs
    (77, 70, 85, 82, 1),
]
PLAY = [(40, 20), (40, 50), (66, 35)]


def mark(draw, scale, off):
    """Draws the mark: 100 units map to `scale` pixels, starting at `off`."""
    k = scale / 100
    for x0, y0, x1, y1, r in BOXES:
        draw.rounded_rectangle([off + x0 * k, off + y0 * k, off + x1 * k, off + y1 * k], radius=r * k, fill=MARK)
    draw.polygon([(off + x * k, off + y * k) for x, y in PLAY], fill=MARK)


def tile(size):
    """The full icon: a rounded indigo-black tile with the mark at 78%."""
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle([0, 0, S - 1, S - 1], radius=S * 0.22, fill=TILE)
    mark(draw, S * 0.78, S * 0.11)
    return img.resize((size, size), Image.LANCZOS)


def foreground(size):
    """Android adaptive foreground: the mark alone inside the 66% safe zone."""
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    mark(ImageDraw.Draw(img), S * 0.5, S * 0.25)
    return img.resize((size, size), Image.LANCZOS)


def main():
    tile(512).save(ROOT / "assets" / "couchmates.png")
    foreground(432).save(ROOT / "assets" / "couchmates_foreground.png")
    big = tile(256)
    big.save(
        ROOT / "windows" / "runner" / "resources" / "app_icon.ico",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    for name, px in {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}.items():
        folder = ROOT / "android" / "app" / "src" / "main" / "res" / f"mipmap-{name}"
        if folder.is_dir():
            tile(px).save(folder / "ic_launcher.png")
    print("Wrote the Couchmates icons.")


if __name__ == "__main__":
    main()
