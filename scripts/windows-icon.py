#!/usr/bin/env python3
"""Write windows/rista.ico from public/icon.png. Run on macOS after the artwork changes."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ROOT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1]
OUT = Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "windows/rista.ico"
SIZES = [16, 24, 32, 48, 64, 256]

entries = []
with tempfile.TemporaryDirectory() as work:
    for size in SIZES:
        one = Path(work) / f"{size}.ico"
        # sips writes a bitmap up to 255 px and a PNG at 256, as Windows expects.
        subprocess.run(["sips", "-s", "format", "ico", "-z", str(size), str(size),
                        ROOT / "public/icon.png", "--out", one],
                       check=True, stdout=subprocess.DEVNULL)
        data = one.read_bytes()
        assert struct.unpack_from("<HHH", data) == (0, 1, 1) and data[6] == size % 256, size
        image = data[struct.unpack_from("<I", data, 18)[0]:]
        if size < 256:
            # Keep the bitmap header and pixels. sips pads the old one-bit mask
            # that follows them wrongly, and the alpha channel replaces it.
            image = image[:40 + 4 * size * size] + bytes((size + 31) // 32 * 4 * size)
        entries.append((data[6:14], image))

offset = 6 + 16 * len(entries)
header = struct.pack("<HHH", 0, 1, len(entries))
for start, image in entries:
    header += start + struct.pack("<II", len(image), offset)
    offset += len(image)
OUT.write_bytes(header + b"".join(image for _, image in entries))
