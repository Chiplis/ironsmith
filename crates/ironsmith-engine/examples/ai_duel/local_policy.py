"""Prepare deterministic policy configurations for the local duel trials."""

import argparse
import json
from copy import deepcopy
from pathlib import Path

from expand_catalog import key, FORMATS, COMMAND


def development(data):
    # This runner schedules all arena roles on entries marked test. Preserve
    # provenance separately so these games cannot be mistaken for validation.
    out = deepcopy(data)
    out["role"] = "development"
    for d in out["decks"]:
        d["original_split"] = d["split"]
        d["split"] = "test" if d["original_split"] == "train" else "unused"
    return out


def verify_split(data, fresh):
    old = {key(d) for d in data["decks"]}
    new = set()
    formats = FORMATS + COMMAND
    for d in fresh["decks"]:
        if (
            d["split"] != "test"
            or key(d) in old
            or key(d) in new
            or d["format"] not in formats
        ):
            raise ValueError("duplicate or unexpected deck in new comparison")
        new.add(key(d))
    for fmt in formats:
        if sum(d["format"] == fmt for d in fresh["decks"]) != 8:
            raise ValueError("expected eight lists per format")


def build(model, base, engines=False, battle=0):
    out = deepcopy(model)
    out.update(resources=True, tactics=True, engines=engines, battle=battle)
    modules = "resources, tactics and battle" if battle else "resources and tactics"
    out["local_iteration"] = dict(
        base=base, requires=f"ai_duel {modules} modules", search=False
    )
    return out


def prepare(root):
    def read(name):
        return json.loads((root / (name + ".json")).read_text())

    def save(name, data):
        with (root / (name + ".json")).open("x") as f:
            json.dump(data, f, allow_nan=False, separators=(",", ":"))

    data = read("decks")
    verify_split(data, read("fresh"))
    save("development", development(data))
    for name, base, extra, battle in [
        ("candidate", "v16", False, 0),
        ("transfer", "v17", False, 0),
        ("challenger", "v16", True, 3),
    ]:
        save(name, build(read(base), base, extra, battle))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    prepare(parser.parse_args().root)
