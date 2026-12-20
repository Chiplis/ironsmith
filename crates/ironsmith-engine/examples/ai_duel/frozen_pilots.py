"""Freeze the deck-specific pilots.

v28-v93 added hand-written plans for single archetypes (Madness Burn, Ruby
Storm, Faeries, Jund Wildfire, Scepter Chant, Dimir Control, Tron/Amulet,
reanimator, Oracle/Doomsday, venture, ...). They are keyed on card-name
tables, help only the lists they were written for, and could never be shown
to help in aggregate on the small panels they were tested on. They stay in
v115 and guide-long as they are, but nothing is added or tuned there any more:
general improvements go through search and learned evaluation, measured with
panel.py.

  python3 frozen_pilots.py check    # exit 1 on any change (also a unittest)
  python3 frozen_pilots.py update   # deliberate: rewrite frozen_pilots.json

`check` fails when
  * a frozen module's source changed (a fix must update the manifest in the
    same change, with panel.py evidence in the commit message),
  * a new source file carries a card-name table (>= NAME_LIMIT quoted card
    names), i.e. a new deck pilot, or
  * policy.rs reads a model field that was not there at the freeze, i.e. a
    new per-deck plan switch.
"""

import hashlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MANIFEST = HERE / "frozen_pilots.json"
FROZEN = [
    "burn.rs", "storm.rs", "faeries.rs", "wildfire.rs", "prison.rs", "control.rs",
    "ramp.rs", "grave_plan.rs", "combo.rs", "venture.rs", "finishers.rs",
    "sequence.rs", "assembly.rs",
]
NAME = re.compile(r'"[A-Z][a-z]+(?:[ ,\'-][A-Za-z]+)+"')
NAME_LIMIT = 8
FIELD = re.compile(r'data\.get\("([a-z_0-9]+)"\)')


def sources():
    return sorted(p for p in HERE.rglob("*.rs") if "target" not in p.parts)


def name_tables():
    out = {}
    for path in sources():
        n = len(set(NAME.findall(path.read_text(errors="replace"))))
        if n >= NAME_LIMIT:
            out[str(path.relative_to(HERE))] = n
    return out


def current():
    return dict(
        frozen={name: hashlib.sha256((HERE / name).read_bytes()).hexdigest() for name in FROZEN},
        name_tables=sorted(name_tables()),
        model_fields=sorted(set(FIELD.findall((HERE / "policy.rs").read_text()))),
    )


def problems():
    want = json.loads(MANIFEST.read_text())
    have = current()
    out = []
    for name, digest in want["frozen"].items():
        if have["frozen"].get(name) != digest:
            out.append(f"{name}: frozen deck pilot changed")
    for name in sorted(set(have["name_tables"]) - set(want["name_tables"])):
        out.append(f"{name}: new card-name table (new deck pilot?)")
    for field in sorted(set(have["model_fields"]) - set(want["model_fields"])):
        out.append(f"policy.rs: new model field {field!r} (new per-deck plan switch?)")
    return out


if __name__ == "__main__":
    if sys.argv[1:] == ["update"]:
        MANIFEST.write_text(json.dumps(current(), indent=1, sort_keys=True) + "\n")
    elif sys.argv[1:] == ["check"]:
        found = problems()
        print("\n".join(found) or "frozen pilots unchanged")
        sys.exit(1 if found else 0)
    else:
        sys.exit(__doc__)
