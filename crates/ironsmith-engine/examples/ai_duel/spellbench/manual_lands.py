"""Apply hand-tuned, early mana sequencing scores to a direct pilot."""
import json
from pathlib import Path
import sys

# resources/development.rs. Prefer casting on curve over redundant colors.
# Discount tapped entry after turn one and reward completion of required pips.
WEIGHTS = [
    0.35, 0.3, -0.15, 0.07, 0.12, 0.08, 0.28, -0.18,
    0.1, 0.25, 0.2, 0.28, 0.42, 0.90, 0.54, 0.5, 1.25, -0.65,
]


def tune(model):
    rows = [[int(i == n) for i in range(18)] for n in (0, 9, 16)]
    model['land_choice'] = dict(
        schema='ironsmith-land-choice-v1', search=True, weights=WEIGHTS,
        checks=[[x, sum(a*b for a, b in zip(x, WEIGHTS))] for x in rows])
    return model


if __name__ == '__main__':
    src, dst = map(Path, sys.argv[1:])
    dst.write_text(json.dumps(tune(json.loads(src.read_bytes())), separators=(',', ':')))
