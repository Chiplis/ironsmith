import sys, glob
from PIL import Image
d = sys.argv[1]; box = tuple(map(int, sys.argv[2].split(',')))
files = sorted(glob.glob(f'{d}/*.jpg'))
ims = [Image.open(f).crop(box) for f in files]
cols = 6; w, h = ims[0].size
rows = (len(ims) + cols - 1) // cols
s = Image.new('RGB', (w * cols, h * rows))
for i, im in enumerate(ims): s.paste(im, ((i % cols) * w, (i // cols) * h))
s.thumbnail((1900, 1900)); s.save(f'{d}.jpg', quality=82); print(s.size, [f.split('/')[-1] for f in files])
