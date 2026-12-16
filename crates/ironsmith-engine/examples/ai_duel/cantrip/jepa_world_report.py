"""Recompute follow-up and transfer evidence without pooling incompatible trials."""

import argparse
from collections import Counter
import csv
import json
from pathlib import Path
from jepa_advantage import points
from jepa_boomerang import MATCHES, FURY, target, fury_target, trial
from jepa_worlds import Host, MODE
from jepa_advantage import describe
from jepa_features import digest
from jepa_pairwise import Paired, checked_gains, score
from jepa_worlds import read, measure, fingerprint


def followups(w):
    results = []
    for f in sorted((w / "train").glob("*.json.gz")):
        old = read(f)
        initial = measure(old["attempts"])
        if initial["net"] < 2:
            continue
        d = read(w / "followup" / f.name)
        cfg = d["settings"]
        if (
            cfg["source"] != digest(f)
            or cfg["actor"] != digest(w / "actor-world")
            or cfg["stream"] != 1
        ):
            raise ValueError("wrong source")
        if {a["salt"] for a in old["attempts"]} & {a["salt"] for a in d["attempts"]}:
            raise ValueError("duplicate sample")
        list(checked_gains(d, d["attempts"]))
        stats = measure(d["attempts"])
        if stats != d["stats"]:
            raise ValueError("wrong result")
        pairs = [a["ends"] for a in d["attempts"] if "gain" in a]
        t, u = [
            sum(points(pair[j]["winner"], d["actor"]) for pair in pairs) for j in (0, 1)
        ]
        if u - t != stats["net"]:
            raise ValueError("point mismatch")
        results.append(
            dict(
                index=int(f.name.split(".")[0]),
                seed=d["seed"],
                turn=d["turn"],
                prompt=d["prompt"],
                teacher=d["teacher"],
                alternative=d["alternative"],
                pilot=initial,
                followup=stats,
                teacher_points=t,
                alternative_points=u,
            )
        )
    return results


def transfer(w, fury=False, replay=False):
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    policy = Paired(w / "fit/paired.adv2")
    seeds = set()
    totals = {"original": Counter(), "other": Counter(), "all": Counter()}
    log = []
    matches = FURY if fury else MATCHES
    choose = fury_target if fury else target
    for folder in ("fury",) if fury else ("transfer", "transfer2"):
        path = w / folder
        cfg = json.loads((path / "settings.json").read_text())
        if any(digest(f) != sha for f, sha in cfg["checksums"].items()):
            raise ValueError("changed snapshot")
        summary = json.loads((path / "summary.json").read_text())
        if cfg["pairs"] != [list(m) for m in matches]:
            raise ValueError("changed schedule")
        for j, (file, a, b) in enumerate(matches):
            c = Counter()
            for i in range(cfg["count"]):
                d = read(path / f"{j}-{i:03}.json.gz")
                seed = cfg["seed"] + 101 * (j * cfg["count"] + i)
                if (
                    seed != d["seed"]
                    or seed in seeds
                    or file != d["file"]
                    or [a, b] != d["pair"]
                ):
                    raise ValueError("wrong deal")
                seeds.add(seed)
                seat = 1 - (seed & 1)
                estimate, proposal = None, None
                if "row" in d:
                    if (
                        d["actor"] != seat
                        or d["row"]["actor"] != seat
                        or d["observation"] != fingerprint(d["row"])
                        or d["choice"] != choose(d["prior"], d["row"], names)
                    ):
                        raise ValueError("target mismatch")
                    # Score this isolated target prompt, irrespective of whether
                    # the one-change policy would already have acted earlier.
                    x = policy.features.compare(d["row"]["x"], d["base"], [d["choice"]])
                    help_score, harm_score = score(policy.model, x)[0]
                    estimate = float(help_score - harm_score)
                    m = policy.propose(d["row"])
                    proposal = m["alternative"] if m else "keep v115"
                if "error" in d["teacher"] or "error" in d.get("end", {}):
                    label = "failed"
                elif "row" not in d:
                    label = "no_match"
                else:
                    delta = points(d["end"]["winner"], seat) - points(
                        d["teacher"]["winner"], seat
                    )
                    if delta != d["gain"]:
                        raise ValueError("wrong score")
                    label = "help" if delta > 0 else "harm" if delta < 0 else "same"
                    if replay and delta:
                        h = Host(file, [a, b], "115", MODE)
                        try:
                            check = trial(h, seed, names, choose)
                        finally:
                            h.close()
                        if dict(file=file, pair=[a, b], **check) != d:
                            raise ValueError("different full-game replay")
                c[label] += 1
                log.append(
                    dict(
                        panel=folder,
                        seed=seed,
                        deck_file=file,
                        opponent_deck=a,
                        acting_deck=b,
                        seat=seat,
                        alternative=(
                            describe(d["row"], d["choice"], names)
                            if "row" in d
                            else None
                        ),
                        result=label,
                        turn=d.get("turn"),
                        teacher_winner=d["teacher"].get("winner"),
                        alternative_winner=d.get("end", {}).get("winner"),
                        gain=d.get("gain"),
                        estimated_gain=estimate,
                        local_proposal=proposal,
                        observation=d.get("observation"),
                    )
                )
            if c != summary[str(j)]:
                raise ValueError("summary mismatch")
            totals["original" if file == "train.json" else "other"].update(c)
            totals["all"].update(c)
    with (w / ("fury.csv" if fury else "transfer.csv")).open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(log[0]))
        writer.writeheader()
        writer.writerows(log)
    return totals


def report(w, replay=False):
    training = json.loads((w / "fit/metrics.json").read_text())
    arena = json.loads((w / "games/verified.json").read_text())
    if arena["policy"] != training["sha256"] or arena["policy"] != digest(
        w / "fit/paired.adv2"
    ):
        raise ValueError("changed model")
    report = dict(
        training=training,
        arena=arena,
        followups=followups(w),
        transfer=transfer(w, replay=replay),
        fury=transfer(w, True, replay=replay),
        replayed_transfer_changes=replay,
    )
    (w / "results.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("w", type=Path)
    p.add_argument("--replay", action="store_true")
    report(**vars(p.parse_args()))
