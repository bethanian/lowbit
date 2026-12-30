"""Draws the lowbit icon: a sphere of light reduced to one bit on an 16x16 lattice."""
from pathlib import Path
from PIL import Image

Bayer = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]
Ink, Paper = (12, 11, 10, 255), (240, 232, 214, 255)

def Draw(n):
    image = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    for y in range(n):
        for x in range(n):
            u, v = (x + .5) / n * 2 - 1, (y + .5) / n * 2 - 1
            d = u * u + v * v
            if d > .98:
                continue
            z = (1 - min(d, 1)) ** .5
            lit = max(0, -.62 * u - .60 * v + .50 * z) ** 1.15
            image.putpixel((x, y), Paper if lit > (Bayer[y % 4][x % 4] + .5) / 16 else Ink)
    return image

Base = {16: 16, 24: 24, 32: 16, 48: 24, 64: 32, 128: 32, 256: 32}
Images = [Draw(b).resize((s, s), Image.NEAREST) for s, b in Base.items()]
Images[-1].save(Path(__file__).parent.parent / "assets/lowbit.ico", sizes=[(s, s) for s in Base], append_images=Images[:-1])
