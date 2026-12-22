"""Draws Pane's icon: a white stack of drives on a black tile, shaded only by
dither (black and white pixels, no greys). Writes every size Windows asks for
to assets/pane.ico, the 256 px picture to assets/pane-256.png (README and
releases) and the same picture to ui/images/pane.png (About and Settings).

    pip install pillow numpy
    python scripts/make_icon.py

The title bar's small mark is the same stack as an SVG, in
ui/components/tabs.luau.
"""
from pathlib import Path

import numpy as np
from PIL import Image

BLACK = (12, 12, 13)
WHITE = (245, 245, 242)
# How much of each face is white: the top is lit, the right side is in shade.
TOP, LEFT, RIGHT = 1.0, 0.5, 0.2

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]

# Below 64 px the stack is placed on whole pixels, so its edges step evenly
# (two across, one down): half the width, a slab's thickness, the distance
# from one slab to the next, how many slabs, and the top corner's row.
SMALL = {
    16: (6, 2, 4, 2, 2),
    20: (8, 2, 4, 2, 3),
    24: (8, 2, 4, 3, 3),
    32: (12, 3, 6, 3, 3),
    40: (14, 4, 7, 3, 4),
    48: (16, 5, 8, 3, 6),
}
# Under 32 px dither reads as noise: the two sides are flat greys instead.
FLAT_BELOW = 32

BAYER = (np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]) + 0.5) / 16


def inside(x, y, points):
    """Which samples are in the convex polygon (its corners anticlockwise)."""
    ok = np.ones_like(x, dtype=bool)
    for (ax, ay), (bx, by) in zip(points, points[1:] + points[:1]):
        ok &= (y - ay) * (bx - ax) - (x - ax) * (by - ay) <= 1e-9
    return ok


def icon(n: int) -> Image.Image:
    small = n in SMALL
    img = np.zeros((n, n, 3)) + BLACK

    def samples(k):
        at = (np.arange(n * k) + 0.5) / k
        return np.meshgrid(at, at)

    def cover(mask, k):
        return mask.reshape(n, k, n, k).mean(axis=(1, 3))

    # Small stacks are drawn without smoothing: they sit on whole pixels.
    k = 1 if small else 8
    x, y = samples(k)

    def paint(points, colour):
        c = cover(inside(x, y, points), k)[..., None]
        img[:] = img * (1 - c) + np.asarray(colour) * c

    def shade(amount):
        """A face's colour: black and white cells, or a flat grey when tiny."""
        if n < FLAT_BELOW:
            grey = {TOP: 1.0, LEFT: 0.66, RIGHT: 0.36}[amount]
            return np.array(BLACK) * (1 - grey) + np.array(WHITE) * grey
        cell = max(1, n // 64)
        i = np.arange(n) // cell % 4
        lit = amount > BAYER[np.ix_(i, i)]
        return np.where(lit[..., None], WHITE, BLACK)

    if small:
        half, thick, step, count, first = SMALL[n]
        rise = half / 2
    else:
        half, rise, thick, step, count, first = 0.33 * n, 0.165 * n, 0.10 * n, 0.155 * n, 3, 0.13 * n
    cx = n / 2
    # From the bottom slab up. Each one cuts a dark gap out of the slab below,
    # short of its top edge, which shows as a white lip.
    gap = step - 1 if small else 0.124 * n
    for s in reversed(range(count)):
        cy = first + rise + s * step
        west, east = (cx - half, cy), (cx + half, cy)
        north, south = (cx, cy - rise), (cx, cy + rise)

        def down(p, d):
            return (p[0], p[1] + d)

        if s < count - 1:
            paint([north, west, down(west, gap), down(south, gap), down(east, gap), east], BLACK)
        paint([west, down(west, thick), down(south, thick), south], shade(LEFT))
        paint([south, down(south, thick), down(east, thick), east], shade(RIGHT))
        paint([north, west, south, east], shade(TOP))

    # The tile: a rounded square, with a little air round it from 32 px up.
    pad = 0 if n < 32 else max(1, round(0.04 * n))
    radius = 0.21 * n
    tx, ty = samples(8)
    qx = np.abs(tx - n / 2) - (n / 2 - pad) + radius
    qy = np.abs(ty - n / 2) - (n / 2 - pad) + radius
    tile = np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) <= radius
    alpha = cover(tile, 8) * 255
    return Image.fromarray(np.dstack([img, alpha]).round().astype(np.uint8), "RGBA")


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    images = [icon(n) for n in SIZES]
    big = images[-1]
    big.save(root / "assets/pane.ico", sizes=[(n, n) for n in SIZES], append_images=images[:-1])
    big.save(root / "assets/pane-256.png")
    big.save(root / "ui/images/pane.png")
    print("wrote assets/pane.ico, assets/pane-256.png and ui/images/pane.png")


if __name__ == "__main__":
    main()
