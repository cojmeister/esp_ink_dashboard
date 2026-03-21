"""Generate weather icons as 1-bit-per-pixel packed byte arrays.

32x32 weather icons (128 bytes each): clear, clouds, rain, snow, thunderstorm, drizzle, mist
16x16 sun icons (32 bytes each): sunrise, sunset

Bit convention: 1 = black pixel, 0 = white/skip, MSB first.
Same format as draw_bitmap() in renderer.rs.
"""

from PIL import Image, ImageDraw
import math


def img_to_raw(img, path):
    """Convert a PIL 1-bit image to raw packed bytes."""
    w, h = img.size
    row_bytes = (w + 7) // 8
    with open(path, "wb") as f:
        for y in range(h):
            row = bytearray(row_bytes)
            for x in range(w):
                if img.getpixel((x, y)) == 0:  # black pixel
                    row[x // 8] |= 0x80 >> (x % 8)
            f.write(row)
    print(f"  {path} ({row_bytes * h} bytes)")


def make_32():
    """Generate 32x32 weather icons."""

    # === CLEAR (sun with rays) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    cx, cy, r = 16, 16, 7
    d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=0, fill=1)
    # Inner filled circle
    d.ellipse([cx - r + 1, cy - r + 1, cx + r - 1, cy + r - 1], outline=0, fill=1)
    d.ellipse([cx - 5, cy - 5, cx + 5, cy + 5], outline=0, fill=0)
    # Rays
    for angle in range(0, 360, 45):
        rad = math.radians(angle)
        x1 = cx + int(9 * math.cos(rad))
        y1 = cy + int(9 * math.sin(rad))
        x2 = cx + int(13 * math.cos(rad))
        y2 = cy + int(13 * math.sin(rad))
        d.line([x1, y1, x2, y2], fill=0, width=1)
    img_to_raw(img, "weather_icon_clear.raw")

    # === CLOUDS ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    # Back cloud (larger, higher)
    d.ellipse([6, 6, 22, 18], outline=0)
    d.ellipse([14, 4, 28, 16], outline=0)
    # Front cloud (lower)
    d.ellipse([2, 12, 18, 24], outline=0)
    d.ellipse([10, 10, 26, 22], outline=0)
    d.ellipse([16, 12, 30, 24], outline=0)
    # Flat bottom
    d.line([4, 23, 29, 23], fill=0)
    img_to_raw(img, "weather_icon_clouds.raw")

    # === RAIN (cloud + vertical lines) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    # Cloud
    d.ellipse([4, 2, 18, 14], outline=0)
    d.ellipse([12, 0, 26, 12], outline=0)
    d.ellipse([0, 6, 14, 16], outline=0)
    d.ellipse([10, 4, 24, 14], outline=0)
    d.line([2, 15, 25, 15], fill=0)
    # Rain drops (diagonal lines)
    for x in [7, 13, 19]:
        d.line([x, 19, x - 2, 25], fill=0)
        d.line([x + 1, 19, x - 1, 25], fill=0)
    img_to_raw(img, "weather_icon_rain.raw")

    # === SNOW (cloud + dots) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    # Cloud (same as rain)
    d.ellipse([4, 2, 18, 14], outline=0)
    d.ellipse([12, 0, 26, 12], outline=0)
    d.ellipse([0, 6, 14, 16], outline=0)
    d.ellipse([10, 4, 24, 14], outline=0)
    d.line([2, 15, 25, 15], fill=0)
    # Snowflakes (asterisk-like dots)
    for cx, cy in [(8, 20), (16, 22), (24, 20), (12, 27), (20, 27)]:
        d.point([cx, cy], fill=0)
        d.point([cx - 1, cy - 1], fill=0)
        d.point([cx + 1, cy - 1], fill=0)
        d.point([cx - 1, cy + 1], fill=0)
        d.point([cx + 1, cy + 1], fill=0)
    img_to_raw(img, "weather_icon_snow.raw")

    # === THUNDERSTORM (cloud + lightning bolt) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    # Cloud
    d.ellipse([4, 2, 18, 14], outline=0)
    d.ellipse([12, 0, 26, 12], outline=0)
    d.ellipse([0, 6, 14, 16], outline=0)
    d.ellipse([10, 4, 24, 14], outline=0)
    d.line([2, 15, 25, 15], fill=0)
    # Lightning bolt
    bolt = [(16, 16), (12, 22), (15, 22), (11, 30), (19, 21), (15, 21), (18, 16)]
    d.polygon(bolt, outline=0, fill=0)
    img_to_raw(img, "weather_icon_thunderstorm.raw")

    # === DRIZZLE (cloud + small dots) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    # Cloud
    d.ellipse([4, 2, 18, 14], outline=0)
    d.ellipse([12, 0, 26, 12], outline=0)
    d.ellipse([0, 6, 14, 16], outline=0)
    d.ellipse([10, 4, 24, 14], outline=0)
    d.line([2, 15, 25, 15], fill=0)
    # Small drizzle dots
    for x, y in [(8, 19), (14, 21), (20, 19), (11, 24), (17, 26), (23, 24)]:
        d.point([x, y], fill=0)
    img_to_raw(img, "weather_icon_drizzle.raw")

    # === MIST (horizontal dashed lines) ===
    img = Image.new("1", (32, 32), 1)
    d = ImageDraw.Draw(img)
    for y in [8, 13, 18, 23]:
        for x_start in range(4, 28, 6):
            d.line([x_start, y, x_start + 3, y], fill=0)
            d.line([x_start, y + 1, x_start + 3, y + 1], fill=0)
    img_to_raw(img, "weather_icon_mist.raw")


def make_16():
    """Generate 16x16 sunrise/sunset icons."""

    # === SUNRISE (half-sun above horizon + upward rays) ===
    img = Image.new("1", (16, 16), 1)
    d = ImageDraw.Draw(img)
    # Horizon line
    d.line([1, 11, 14, 11], fill=0)
    # Half circle (sun above horizon)
    d.arc([4, 6, 12, 14], 180, 0, fill=0)
    d.arc([5, 7, 11, 13], 180, 0, fill=0)
    # Upward rays
    d.line([8, 1, 8, 4], fill=0)  # top
    d.line([3, 4, 5, 6], fill=0)  # left
    d.line([13, 4, 11, 6], fill=0)  # right
    # Ground lines
    d.line([1, 13, 5, 13], fill=0)
    d.line([11, 13, 14, 13], fill=0)
    img_to_raw(img, "weather_icon_sunrise.raw")

    # === SUNSET (half-sun at horizon + downward arrow) ===
    img = Image.new("1", (16, 16), 1)
    d = ImageDraw.Draw(img)
    # Horizon line
    d.line([1, 11, 14, 11], fill=0)
    # Half circle (sun at horizon)
    d.arc([4, 6, 12, 14], 180, 0, fill=0)
    d.arc([5, 7, 11, 13], 180, 0, fill=0)
    # Downward arrow
    d.line([8, 1, 8, 5], fill=0)  # shaft
    d.line([6, 3, 8, 5], fill=0)  # left arrowhead
    d.line([10, 3, 8, 5], fill=0)  # right arrowhead
    # Ground lines
    d.line([1, 13, 5, 13], fill=0)
    d.line([11, 13, 14, 13], fill=0)
    img_to_raw(img, "weather_icon_sunset.raw")


if __name__ == "__main__":
    print("Generating 32x32 weather icons...")
    make_32()
    print("Generating 16x16 sun icons...")
    make_16()
    print("Done!")
