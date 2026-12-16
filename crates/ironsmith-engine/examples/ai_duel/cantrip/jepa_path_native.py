"""Replay fixed development prefixes to compare incremental forecasts to fresh forks."""

import argparse
import json
from pathlib import Path
from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_match import Watch
from jepa_worlds import Host, MODE, fingerprint, read, save, manifest

CASES = [(28, 1, 13), (4, 0, 2), (21, 0, 26)]


def check(w, d, seat, target, incremental):
    moves = {m["index"]: m for m in d["changes"]}
    p = next(p for p in d["probes"] if p["index"] == target)
    s = p.get("screen", p)
    row = w.ask("start", d["seed"], 2)
    for j in range(target):
        move = row["base"]
        if j in moves:
            m = moves[j]
            if (
                row["actor"] != seat
                or move != m["base"]
                or fingerprint(row) != m["observation"]
            ):
                raise ValueError("wrong prefix")
            move = m["choice"]
        row = w.ask("play", move)
    if (
        row["actor"] != seat
        or row["base"] != s["choices"][0]
        or fingerprint(row) != p["observation"]
    ):
        raise ValueError("wrong root")
    salt = s["trials"][0]["salt"]
    moves = s["choices"][:3]
    if incremental:
        result = w.ask("paths", salt, moves, 5, {})
        if "error" in result:
            raise ValueError(result["error"])
        for arm, depth in (
            (moves, 0),
            (moves, 6),
            (moves[::-1], 3),
            ([moves[0]] * 2, 3),
        ):
            if w.ask("paths", salt, arm, depth, {}) != {
                "error": "invalid sampled paths"
            }:
                raise ValueError("invalid command accepted")
    else:
        result = dict(boundaries=[], stopped=None)
        for h in range(5):
            values = w.ask("opposed", salt, moves, h, {})
            if isinstance(values, dict):
                result["stopped"] = values["error"]
                break
            result["boundaries"].append(values)
    layers = result["boundaries"]
    if not layers or (len(layers) == 5) != (result["stopped"] is None):
        raise ValueError("missing stopping rule")
    for offset, layer in enumerate(layers):
        if len(layer) != len(moves):
            raise ValueError("partial menu")
        for j, leaf in enumerate(layer):
            if "winner" in leaf:
                if any(rest[j] != leaf for rest in layers[offset + 1 :]):
                    raise ValueError("changed terminal")
            elif (
                leaf["turn"] != p["turn"] + 1 + offset
                or leaf["actor"] != seat
                or leaf["sampled_opponent"]["actor"] != 1 - seat
                or "truth" in leaf
                or "truth" in leaf["sampled_opponent"]
            ):
                raise ValueError("wrong sampled view")
    return dict(
        result,
        observation=p["observation"],
        salt=salt,
        seat=seat,
        choices=moves,
        turn=p["turn"],
    )


def main(root, out):
    panel = settings("development")
    source = root / "resources-segments"
    actors = ["actor-paths", "actor-history"]
    manifest(
        out,
        dict(
            schema=1,
            program=digest(__file__),
            actors={k: digest(root / k) for k in actors},
            mode=MODE,
            teacher=digest("v115.json"),
            config=digest(source / "settings.json"),
            cases=[list(x) for x in CASES],
        ),
    )
    results = []
    for i, seat, target in CASES:
        g = panel["games"][i]
        data = read(source / f"{i:03}-{seat}.json.gz")
        audit(data, g, seat)
        pair = []
        for actor in actors:
            dest = out / f"{i:03}-{seat}-{actor}.json.gz"
            if not dest.exists():
                host = Host(g["file"], g["pair"], "115", MODE, actor=root / actor)
                try:
                    rec = check(
                        Watch(host, segments=True),
                        data,
                        seat,
                        target,
                        actor == actors[0],
                    )
                finally:
                    host.close()
                save(dest, rec)
            pair.append(read(dest))
            print(i, seat, target, actor, len(pair[-1]["boundaries"]), flush=True)
        if pair[0] != pair[1]:
            raise ValueError("forecast differs from independent forks")
        leaves = [x for layer in pair[0]["boundaries"] for x in layer]
        results.append(
            dict(
                deal=i,
                seat=seat,
                prompt=target,
                leaves=len(leaves),
                terminal=sum("winner" in x for x in leaves),
                files={k: digest(out / f"{i:03}-{seat}-{k}.json.gz") for k in actors},
            )
        )
    if not 0 < sum(r["terminal"] for r in results) < sum(r["leaves"] for r in results):
        raise ValueError("missing test condition")
    report = dict(settings=digest(out / "settings.json"), checks=results)
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    main(**vars(p.parse_args()))
