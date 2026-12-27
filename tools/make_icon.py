"""Renders assets/icon.svg into icon.ico and icon.png with headless Edge."""

import pathlib
import struct
import subprocess
import sys
import tempfile

ASSETS = pathlib.Path(__file__).resolve().parent.parent / "assets"
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def render(tmp: pathlib.Path, size: int) -> bytes:
    svg = (ASSETS / ("icon-small.svg" if size <= 32 else "icon.svg")).read_text("utf-8")
    page = tmp / f"{size}.html"
    page.write_text(
        f"<style>*{{margin:0}}svg{{display:block;width:{size}px;height:{size}px}}</style>{svg}", "utf-8"
    )
    out = tmp / f"{size}.png"
    subprocess.run(
        [EDGE, "--headless", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
         f"--user-data-dir={tmp / 'profile'}", "--default-background-color=00000000",
         f"--window-size={size},{size}", f"--screenshot={out}", page.as_uri()],
        check=True, capture_output=True, timeout=60,
    )
    data = out.read_bytes()
    if struct.unpack(">II", data[16:24]) != (size, size):
        sys.exit(f"wrong size for {size}")
    return data


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as name:
    images = [render(pathlib.Path(name), size) for size in SIZES]

offset = 6 + 16 * len(images)
header, body = struct.pack("<HHH", 0, 1, len(images)), b""
for size, data in zip(SIZES, images):
    header += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset + len(body))
    body += data
(ASSETS / "icon.ico").write_bytes(header + body)
(ASSETS / "icon.png").write_bytes(images[-1])
(ASSETS / "title.png").write_bytes(images[SIZES.index(40)])
print("icon.ico", len(header + body), "bytes")
