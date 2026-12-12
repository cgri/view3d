"""Generates assets/view3d.ico: an isometric shaded cube on a rounded dark tile."""
import math
from pathlib import Path
from PIL import Image, ImageDraw

S = 1024  # draw large, downsample for anti-aliasing
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle([40, 40, S - 40, S - 40], radius=190, fill=(34, 39, 48, 255))

cx, cy, r = S / 2, S / 2 + 20, 330
def p(angle_deg, scale=1.0, dy=0.0):
    a = math.radians(angle_deg)
    return (cx + r * scale * math.cos(a), cy + r * scale * math.sin(a) + dy)

top = (cx, cy - r)
center = (cx, cy)
upper_right, lower_right = p(-30), p(30)
bottom = (cx, cy + r)
lower_left, upper_left = p(150), p(210)

d.polygon([top, upper_right, center, upper_left], fill=(214, 222, 235, 255))      # top face
d.polygon([upper_left, center, bottom, lower_left], fill=(122, 135, 156, 255))    # left face
d.polygon([center, upper_right, lower_right, bottom], fill=(78, 140, 220, 255))   # right face
edge = (20, 24, 30, 255)
for a, b in [(top, upper_right), (upper_right, lower_right), (lower_right, bottom), (bottom, lower_left),
             (lower_left, upper_left), (upper_left, top), (center, upper_right), (center, upper_left), (center, bottom)]:
    d.line([a, b], fill=edge, width=14, joint="curve")

out = Path(__file__).with_name("view3d.ico")
img.resize((256, 256), Image.LANCZOS).save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
print(out)
