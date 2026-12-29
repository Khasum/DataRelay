"""Generate the small project-owned icon used by the Tauri bundle.

The output is a deterministic 32x32 ICO containing one uncompressed 32-bit
BGRA bitmap. It uses only Python's standard library, so a clean checkout can
recreate the binary without downloading an image package or copying a third-
party asset.
"""

from __future__ import annotations

import struct
from pathlib import Path


SIZE = 32
TEAL = (24, 124, 128, 255)
WHITE = (255, 255, 255, 255)
TRANSPARENT = (0, 0, 0, 0)


def paint() -> list[list[tuple[int, int, int, int]]]:
    pixels = [[TRANSPARENT for _ in range(SIZE)] for _ in range(SIZE)]

    # A simple rounded square with a white relay glyph. Every pixel is chosen
    # here, keeping the icon stable across Windows and Linux build hosts.
    for y in range(SIZE):
        for x in range(SIZE):
            if 3 <= x <= 28 and 3 <= y <= 28:
                if (x in (3, 28) and y in (3, 4, 27, 28)) or (
                    y in (3, 28) and x in (3, 4, 27, 28)
                ):
                    continue
                pixels[y][x] = TEAL

    # Three white relay bars and a short center link.
    for y in range(9, 13):
        for x in range(9, 23):
            pixels[y][x] = WHITE
    for y in range(14, 18):
        for x in range(9, 23):
            pixels[y][x] = WHITE
    for y in range(19, 23):
        for x in range(9, 23):
            pixels[y][x] = WHITE
    for y in range(12, 20):
        for x in range(14, 18):
            pixels[y][x] = WHITE
    return pixels


def write_ico(destination: Path) -> None:
    pixels = paint()
    xor = bytearray()
    for row in reversed(pixels):
        for red, green, blue, alpha in row:
            xor.extend((blue, green, red, alpha))
    # A zero AND mask means all pixels are opaque according to the alpha byte.
    and_mask = bytes(((SIZE + 31) // 32) * 4 * SIZE)
    dib = struct.pack(
        "<IiiHHIIiiII",
        40,
        SIZE,
        SIZE * 2,
        1,
        32,
        0,
        len(xor) + len(and_mask),
        0,
        0,
        0,
        0,
    )
    image = dib + xor + and_mask
    directory = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack(
        "<BBBBHHII",
        SIZE,
        SIZE,
        0,
        0,
        1,
        32,
        len(image),
        6 + 16,
    )
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(directory + entry + image)


if __name__ == "__main__":
    write_ico(Path(__file__).parents[1] / "src-tauri" / "icons" / "icon.ico")
