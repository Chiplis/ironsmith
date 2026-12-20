"""Export both checked web inference payloads from the pinned player release."""
import argparse
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from prepare import KERNEL, ROOT, WEB, digest, weights


def registry(kernel, cards):
    # The pinned model distinguishes e.g. FAERIE from Faerie.
    definitions = subprocess.check_output(
        ["git", "-C", kernel, "show", f"{KERNEL}:mtg-kernel/src/card_def.rs"], text=True
    )
    ids = {}
    for index, name in re.findall(r"(\d+) => Subtype::(\w+),", definitions):
        if name.endswith("AllCaps"):
            name = name[:-7].upper()
        ids[name] = int(index)

    def lookup(name):
        key = name.replace("'", "").replace("-", "")
        return ids[key if key in ids else key.title()]

    rows = [[c["name"], sorted(lookup(t) for t in c["subtypes"])] for c in cards]
    return "[\n  " + ",\n  ".join(json.dumps(row) for row in rows) + "\n]\n"


def export(kernel, archive, out):
    cards = json.loads(subprocess.check_output(
        ["git", "-C", kernel, "show", f"{KERNEL}:data/cards_v1.json"]
    ))["cards"]
    names = [card["name"] for card in cards]
    if len(names) != 192 or len(set(names)) != len(names):
        raise ValueError("unexpected Pauper registry")
    with TemporaryDirectory() as tmp:
        lab = Path(tmp)
        weights(archive, lab)
        for version in (3, 4):
            bot = f"basilisk-{version}"
            data = (lab / "weights" / bot / "parameters.f32le").read_bytes()
            # Identical to the official browser payload. Rows above 192
            # are unreachable in this registry. Keep padding row zero.
            payload = data[:193 * 64] + data[65537 * 64:]
            if digest(payload) != WEB[bot]:
                raise ValueError(f"unexpected {bot} parameters")
            (out / f"b{version}.f32le").write_bytes(payload)
        (out / "cards.json").write_text(registry(kernel, cards))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    export(args.kernel, args.archive, ROOT.parent / "cantrip" / "basilisk")
