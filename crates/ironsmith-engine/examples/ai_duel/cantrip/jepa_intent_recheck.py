"""Evaluate follow-up decisions afresh at the public menu actually reached."""

import argparse
from collections import Counter
import json
from pathlib import Path
import random
import torch

from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_intent import better, MARGIN
from jepa_match import Watch, partial
from jepa_position import Rater
from jepa_worlds import Host, MODE, UNSAMPLEABLE, fingerprint, manifest, read, save


def compare(host, rater, row, choice):
    if (
        "truth" in row
        or row["base"] == choice
        or not 0 <= choice < bytes.fromhex(row["x"])[4]
    ):
        raise ValueError("invalid follow-up")
    rng = random.Random("follow-check-v1:" + fingerprint(row))
    attempts = []
    successes = 0
    for _ in range(4):
        salt = rng.getrandbits(56)
        pair = host.ask("conditioned", salt, [row["base"], choice], 2, {})
        if isinstance(pair, dict):
            attempts.append(dict(salt=salt, error=pair["error"]))
            if pair["error"] in UNSAMPLEABLE or pair["error"] == "long priority window":
                break
            continue
        if len(pair) != 2:
            raise ValueError("missing arm")
        v = rater.values(pair, row["actor"])
        attempts.append(
            dict(salt=salt, values=v.tolist(), terminal=["winner" in s for s in pair])
        )
        successes += 1
        if successes == 2:
            break
    return dict(
        samples=attempts,
        status=(
            "unavailable" if successes < 2 else "keep" if better(attempts) else "revert"
        ),
    )


def predict(game, data, actor, rater):
    seat = data["seat"]
    targets = {p["index"]: p for p in data["probes"] if "intent_from" in p}
    moves = {m["index"]: (n, m) for n, m in enumerate(data["changes"], 1)}
    if not targets or not targets.keys() <= moves.keys():
        raise ValueError("bad follow-up set")
    raw = Host(game["file"], game["pair"], "115", MODE, actor=actor)
    host = Watch(raw, segments=True)
    results = []
    try:
        row = host.ask("start", game["seed"], 2)
        for i in range(max(targets) + 1):
            if "x" not in row or "truth" in row:
                raise ValueError("lost observation")
            action = row["base"]
            if i in moves:
                n, m = moves[i]
                if (
                    row["actor"] != seat
                    or m["base"] != action
                    or m["observation"] != fingerprint(row)
                ):
                    raise ValueError("changed decision")
                action = m["choice"]
                if i in targets:
                    p = targets[i]
                    if p["observation"] != m["observation"] or p["chosen"] != action:
                        raise ValueError("changed follow-up")
                    results.append(
                        dict(
                            n=n,
                            prompt=i,
                            turn=row["turn"],
                            rule=p["rule"],
                            observation=m["observation"],
                            **compare(host, rater, row, action),
                        )
                    )
            if i < max(targets):
                row = host.ask("play", action)
    finally:
        raw.close()
    return results


def run(root, out):
    torch.set_num_threads(1)
    folder = root / "intent-dev"
    actor = root / "actor-beam"
    panel = settings("development")
    cfg = json.loads((folder / "settings.json").read_text())
    report = json.loads((folder / "audit.json").read_text())
    if (
        report["split"] != "development"
        or report["config"] != digest(folder / "settings.json")
        or cfg["schedule"] != digest(root / "dev/settings.json")
        or not cfg["cfg"].get("intent")
        or panel != json.loads((root / "dev/settings.json").read_text())
        or digest(actor) != cfg["cfg"]["actor_sha256"]
        or digest(root / "position.pt") != cfg["cfg"]["position_sha256"]
    ):
        raise ValueError("unmatched player")
    files = [
        folder / f"{i:03}-{s}.json.gz"
        for i in range(len(panel["games"]))
        for s in (0, 1)
    ]
    manifest(
        out,
        dict(
            sources={f.name: digest(f) for f in files},
            code=digest(__file__),
            teacher=digest("actor"),
            settings=digest(folder / "settings.json"),
            margin=MARGIN,
            audit=digest(folder / "audit.json"),
            horizon=2,
        ),
    )
    rater = Rater(root / "position.pt", "both")
    predicted = {}
    # Freeze all fresh forecasts before reading the actual prefix outcomes.
    for j, f in enumerate(files):
        d = read(f)
        game = panel["games"][j // 2]
        audit(d, game, j % 2)
        if not any("intent_from" in p for p in d["probes"]):
            continue
        path = out / ("forecast-" + f.name)
        if not path.exists():
            save(path, predict(game, d, actor, rater))
        rows = read(path)
        expected = [p["index"] for p in d["probes"] if "intent_from" in p]
        if [r["prompt"] for r in rows] != expected:
            raise ValueError("missing prediction")
        predicted[j] = rows
        print(f.name, [r["status"] for r in rows], flush=True)
    total = sum(map(len, predicted.values()))
    if total != report["contrasts"][0]["policy_counts"]["follow_up_changes"]:
        raise ValueError("incomplete forecast set")
    manifest(
        out / "predictions",
        {files[j].name: digest(out / ("forecast-" + files[j].name)) for j in predicted},
    )
    counts = Counter()
    rows = []
    for j, group in predicted.items():
        f = files[j]
        game = panel["games"][j // 2]
        d = read(f)
        seat = d["seat"]
        for r in group:
            ends = []
            for n in [r["n"] - 1, r["n"]]:
                dest = out / f"prefix-{j:03}-{n:02}.json.gz"
                if not dest.exists():
                    save(dest, partial(game, d, n))
                ends.append(read(dest))
            status = "unresolved"
            if all("winner" in e for e in ends):
                diff = int(ends[1]["winner"] == seat) - int(ends[0]["winner"] == seat)
                status = {-1: "harm", 0: "unchanged", 1: "rescue"}[diff]
            counts[r["status"] + "/" + status] += 1
            rows.append(
                dict(
                    file=f.name,
                    prompt=r["prompt"],
                    outcome=status,
                    decision=r["status"],
                    before=ends[0].get("winner"),
                    after=ends[1].get("winner"),
                )
            )
            print(rows[-1], flush=True)
    result = dict(
        counts=counts,
        records=rows,
        games=len(predicted),
        deals=len({j // 2 for j in predicted}),
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(counts)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    run(**vars(p.parse_args()))
