"""Draws the icon: python desktop/icon.py (needs Pillow). The result is kept in the repo."""
from PIL import Image, ImageDraw
import os
here = os.path.dirname(os.path.abspath(__file__)); n = 1024
im = Image.new("RGBA", (n, n)); d = ImageDraw.Draw(im)
d.rounded_rectangle((24, 24, n - 24, n - 24), 220, fill="#23211E")
def line(points, w=92):
    d.line(points, fill="#E08D6D", width=w, joint="curve")
    for x, y in points: d.ellipse((x - w / 2, y - w / 2, x + w / 2, y + w / 2), fill="#E08D6D")
line([(290, 300), (500, 512), (290, 724)]); line([(560, 740), (760, 740)])
im.resize((256, 256), Image.LANCZOS).save(os.path.join(here, "icon.png"))
im.save(os.path.join(here, "icon.ico"), sizes=[(s, s) for s in (16, 20, 24, 32, 48, 64, 128, 256)])
open(os.path.join(here, "icon.rgba"), "wb").write(im.resize((64, 64), Image.LANCZOS).tobytes())
