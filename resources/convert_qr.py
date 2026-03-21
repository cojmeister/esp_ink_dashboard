"""Generate QR codes and export as 150x150 monochrome 1-bit-per-pixel packed byte arrays.

Output: 2850 bytes each (19 bytes/row x 150 rows).
Bit convention: 1 = black pixel, 0 = white/skip, MSB first.

Requires: pip install "qrcode[pil]"
"""

import qrcode
from PIL import Image

QR_CODES = [
    ("WIFI:T:nopass;S:Ink-Dashboard;;", "ap_wifi_qr_150.raw"),
    ("http://ink-dashboard.local/", "sta_local_qr_150.raw"),
]

for data, dst in QR_CODES:
    img = qrcode.make(data).resize((150, 150), Image.NEAREST).convert("1")
    with open(dst, "wb") as f:
        for y in range(150):
            row = bytearray(19)
            for x in range(150):
                if img.getpixel((x, y)) == 0:  # black pixel
                    row[x // 8] |= 0x80 >> (x % 8)
            f.write(row)
    print(f"Generated {dst} ({data})")
