"""look/boxes.py <scene-theme>…: where the texts of the page and of the app stand apart. Run piece.sh with LOOK_BOXES=1 first."""
import json, re, sys
from pathlib import Path

out = Path(__file__).parent / ".out"


def page(name):
    for line in (out / f"{name}.web.txt").read_text().splitlines():
        found = re.match(r'\s*\S+?(?:\[.*?\])? (-?[\d.]+) (-?[\d.]+) ([\d.]+) ([\d.]+)(.*)', line)
        said = found and re.search(r' "(.*)" font=\S+ (\S+)', found[5])
        if said:
            yield said[1].strip(), [float(found[at]) for at in range(1, 5)], said[2]


def app(name):
    for line in (out / f"{name}.gpui.txt").read_text().splitlines():
        x, y, width, height, said = line.split(" ", 4)
        yield json.loads(said).strip()[:60].strip(), [float(side) for side in (x, y, width, height)]


for name in sys.argv[1:]:
    print(name)
    mine = {}
    for said, box in app(name):
        mine.setdefault(said, []).append(box)
    missing = []
    for said, (x, y, width, height), font in page(name):
        if not said:
            continue
        if not mine.get(said):
            missing.append(said)
            continue
        box = min(mine[said], key=lambda box: abs(box[0] - x) + abs(box[1] + box[3] / 2 - y - height / 2))
        mine[said].remove(box)
        right, down = box[0] - x, box[1] + box[3] / 2 - y - height / 2
        # Text inside a page's padded box starts further in; what stands out is where it goes the other way, or down.
        # A page's box may be wider than its text; the app's stands for the text alone.
        if abs(down) > 0.75 or abs(right) > 0.75 or box[2] > width + 1:
            print(f"  {right:+7.1f} {down:+7.1f}  {box[2]:6.1f} of {width:6.1f}  at {x:.0f},{y:.0f} {font}  {said[:60]!r}")
    if missing:
        print("  only in the page:", missing[:40])
