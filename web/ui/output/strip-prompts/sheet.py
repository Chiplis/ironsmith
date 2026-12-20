import sys, os
from PIL import Image, ImageDraw
out = sys.argv[1]; names = sys.argv[2:]
rows = []
for n in names:
    strip = Image.open(f"{n}-strip.png")
    dock = Image.open(f"{n}-dock.png") if os.path.exists(f"{n}-dock.png") else None
    rows.append((n, strip, dock))
W = max(s.width + (d.width + 12 if d else 0) for _, s, d in rows)
H = sum(max(s.height, d.height if d else 0) + 20 for _, s, d in rows)
sheet = Image.new("RGB", (W, H), (24, 24, 28)); draw = ImageDraw.Draw(sheet); y = 0
for n, s, d in rows:
    draw.text((6, y + 4), n, fill=(255, 220, 120)); y += 20
    sheet.paste(s, (0, y))
    if d: sheet.paste(d, (s.width + 12, y))
    y += max(s.height, d.height if d else 0)
sheet.save(out)
