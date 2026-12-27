# look/sheet.py <picture> [x y w h] [scale]: web, gpui and what differs side by side, in look/.out/sheet.png.
# <picture> is the name before .web.png; x y w h are CSS pixels.
import os
import sys

from PIL import Image

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), ".out")
name = sys.argv[1]
area = [int(n) for n in sys.argv[2:6]] if len(sys.argv) > 5 else None
scale = int(sys.argv[6]) if len(sys.argv) > 6 else 1
parts = [Image.open(f"{out}/{name}.{side}.png").convert("RGB") for side in ("web", "gpui", "diff")]
if area:
    x, y, w, h = area
    parts = [part.crop((x * 2, y * 2, (x + w) * 2, (y + h) * 2)) for part in parts]
w, h = parts[0].size
sheet = Image.new("RGB", ((w * scale + 8) * 3, h * scale), "red")
for at, part in enumerate(parts):
    sheet.paste(part.resize((part.width * scale, part.height * scale), 0), (at * (w * scale + 8), 0))
sheet.save(f"{out}/sheet.png")
print(sheet.size)
