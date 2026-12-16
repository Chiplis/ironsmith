"""Audit menu coverage on matched training interventions before full-game experiments."""

import argparse
import json
from pathlib import Path
import numpy as np

from jepa_features import digest, unpack
from jepa_reversal import read, features, sigmoid
from jepa_turn import tempo_options
from jepa_windows import candidates, MARGIN
from jepa_worlds import manifest
from network import model


def records(root):
    # The two-seat data reader binds every source shard to the 38 training
    # shards. The reserved transformer check starts immediately after these.
    data, sha = read(root, 38, 24)
    near = data["depth"] == 1
    x = data["x"][near]
    g = features(x)[0]
    u = sigmoid(x[:, :, 14:]).mean(2)
    lookup = {}
    for i, k in enumerate(np.flatnonzero(near)):
        key = tuple(int(data[name][k]) for name in ("deal", "turn", "seat"))
        if key in lookup:
            raise ValueError("nonunique paired turn")
        lookup[key] = (
            float(g[i, 1] - g[i, 0]),
            float(u[i, 1] - u[i, 0]),
            float(data["y"][k, 1] - data["y"][k, 0]),
        )
    rows = []
    for shard in range(38):
        with np.load(root / "card-data-0" / f"{shard:03}.npz", allow_pickle=False) as f:
            examples = f["examples"]
            examples = examples[examples["action"] != examples["base"]]
            offsets, blob = f["offsets"], f["blob"]
        for e in examples:
            i = e["state"]
            raw = blob[offsets[i] : offsets[i + 1]].tobytes()
            kind = int(unpack([raw])["cats"][0, 0, 4])
            if not 0 < kind <= len(model.LAYOUT["ask_kinds"]):
                raise ValueError("unknown prompt")
            row = dict(
                x=raw.hex(),
                actor=int(e["seat"]),
                turn=int(e["turn"]),
                ask=model.LAYOUT["ask_kinds"][kind - 1],
                base=int(e["base"]) - raw[3],
            )
            a = int(e["action"]) - raw[3]
            if not 0 <= a < raw[4] or a == row["base"]:
                raise ValueError("invalid counterfactual")
            guide = a in tempo_options(row, False)
            resources = a in tempo_options(row, True)
            role, moves = candidates(row)
            extra = a in moves
            if extra and resources:
                raise ValueError("existing option counted as additional")
            key = tuple(int(e[name]) for name in ("deal", "turn", "seat"))
            gain = float(e["winner"] - e["teacher"])
            delta = None
            if key in lookup:
                g, u, y = lookup.pop(key)
                if gain != y:
                    raise ValueError("outcome changed in alignment")
                delta = g if role == "pass" else (g + u) / 2
            rows.append(
                dict(
                    deal=key[0],
                    gain=gain,
                    guide=guide,
                    resources=resources,
                    extra=extra,
                    role=role,
                    delta=delta,
                )
            )
        if shard % 5 == 4:
            print(shard + 1, len(rows), flush=True)
    if lookup:
        raise ValueError("unmatched training branch")
    return rows, sha


def summarize(items):
    return dict(
        pairs=len(items),
        deals=len({r["deal"] for r in items}),
        rescues=sum(r["gain"] == 1 for r in items),
        harms=sum(r["gain"] == -1 for r in items),
        rescued_deals=len({r["deal"] for r in items if r["gain"] == 1}),
    )


def report(rows):
    result = {"all": summarize(rows)}
    for name in ("guide", "resources", "extra"):
        result[name] = summarize([r for r in rows if r[name]])
    for name in ("land", "pass", "cast"):
        options = [r for r in rows if r["extra"] and r["role"] == name]
        paired = [r for r in options if r["delta"] is not None]
        chosen = [r for r in paired if r["delta"] >= MARGIN]
        result[name] = dict(
            candidates=summarize(options),
            paired=summarize(paired),
            recommended=summarize(chosen),
        )
    return result


def run(root, out):
    rows, sha = records(root)
    manifest(
        out,
        dict(
            data=sha,
            margin=MARGIN,
            source={
                p: digest(Path(__file__).with_name(p))
                for p in (
                    "jepa_coverage.py",
                    "jepa_turn.py",
                    "jepa_windows.py",
                    "jepa_reversal.py",
                    "jepa_views.py",
                )
            },
        ),
    )
    r = report(rows)
    (out / "result.json").write_text(json.dumps(r, indent=2) + "\n")
    print(json.dumps(r))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    run(**vars(p.parse_args()))
