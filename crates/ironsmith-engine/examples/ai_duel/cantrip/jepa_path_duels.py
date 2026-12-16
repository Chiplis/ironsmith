"""Frozen paired development study of path aggregation versus v115."""

import argparse
import json
from collections import Counter
from pathlib import Path

import numpy as np
import torch

from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_match import play, verify, Watch
from jepa_path_player import (
    BUDGET,
    MARGIN,
    FLOOR,
    DEPTH,
    POLICIES,
    Search,
    verify as verify_scores,
)
from jepa_report import interval
from jepa_views import evidence
from jepa_worlds import Host, MODE, manifest, read, save

HERE = Path(__file__).resolve().parent


def load(p):
    return json.loads(p.read_text())


def register(root, out):
    fit = root / "path-fit-38"
    data = root / "paths-38"
    native = root / "paths-native"
    dev = root / "dev"
    panel = settings("development")
    if (
        load(dev / "settings.json") != panel
        or len(panel["games"]) != 48
        or load(data / "settings.json")["models"] != evidence(root)
        or load(data / "audit.json")["paths"] != digest(data / "result.json")
        or load(fit / "audit.json")["report"] != digest(fit / "result.json")
        or load(fit / "result.json")["weights"] != digest(fit / "weights/settings.json")
        or load(fit / "weights/settings.json")["data"] != digest(data / "result.json")
        or load(fit / "settings.json")["code"]["jepa_path_value.py"]
        != digest(HERE / "jepa_path_value.py")
    ):
        raise ValueError("unverified development study")
    checks = load(native / "result.json")
    config = load(native / "settings.json")
    if (
        checks["settings"] != digest(native / "settings.json")
        or config["actors"]["actor-paths"] != digest(root / "actor-paths")
        or config["teacher"] != digest("v115.json")
        or len(checks["checks"]) != 3
    ):
        raise ValueError("unverified path actor")
    for rec in checks["checks"]:
        files = [
            native / f"{rec['deal']:03}-{rec['seat']}-{name}.json.gz"
            for name in rec["files"]
        ]
        if (
            len(files) != 2
            or any(
                digest(f) != sha
                for f, sha in zip(files, rec["files"].values(), strict=True)
            )
            or read(files[0]) != read(files[1])
        ):
            raise ValueError("inconsistent native replay")
    spec = dict(
        schema=1,
        development=digest(dev / "settings.json"),
        actor=config["actors"]["actor-paths"],
        baseline=panel["checksums"],
        mode=MODE,
        native=digest(native / "result.json"),
        models=evidence(root),
        weights=digest(fit / "weights/settings.json"),
        policies=list(POLICIES),
        budget=BUDGET,
        margin=MARGIN,
        minimum=FLOOR,
        depth=DEPTH,
        attempts=4,
        required=2,
        games=2 * len(panel["games"]),
        primary="Outright win difference static-5 minus two-3. V115 in the other seat. Draws and errors count as non-wins.",
        cluster="Resample each deal as a pair. Repeat every completed game with the original actor.",
        source={
            name: digest(HERE / name)
            for name in (
                "jepa_path_duels.py",
                "jepa_path_player.py",
                "jepa_path_value.py",
                "jepa_views.py",
                "jepa_dual.py",
                "jepa_race.py",
                "jepa_position.py",
                "jepa_features.py",
                "jepa_match.py",
                "jepa_worlds.py",
                "jepa_turn.py",
                "jepa_advantage.py",
                "jepa_campaign.py",
                "jepa_campaign_report.py",
                "jepa_report.py",
                "search.py",
                "cantrip_lab.rs",
                "coach.rs",
            )
        },
    )
    manifest(out, spec)
    return panel, load(fit / "weights/settings.json")["models"]["static-5"]


def common_prefix(left, right):
    """The same sampled draw must be identical until the first changed action."""
    shared = 0
    for p, q in zip(left["probes"], right["probes"]):
        if any(
            p[k] != q[k]
            for k in ("turn", "index", "ask", "observation", "choices", "names")
        ):
            raise ValueError("different root before divergence")
        for a, b in zip(p["trials"], q["trials"]):
            if {k: v for k, v in a.items() if k != "values"} != {
                k: v for k, v in b.items() if k != "values"
            }:
                raise ValueError("unmatched hidden draw")
            shared += 1
        if p["chosen"] != q["chosen"]:
            return shared
    if (
        len(left["probes"]) != len(right["probes"])
        or left["changes"] != right["changes"]
        or any(
            left["end"].get(k) != right["end"].get(k)
            for k in ("winner", "turn", "life", "error")
        )
    ):
        raise ValueError("unexplained trajectory difference")
    return shared


def run(root, out, register_only=False):
    torch.set_num_threads(1)
    panel, weights = register(root, out)
    if register_only:
        return
    search = Search(root, weights)
    rows = {k: [] for k in POLICIES}
    stats = {k: Counter() for k in POLICIES}
    results = {}
    shared = 0
    changed = 0
    replays = 0
    for i, g in enumerate(panel["games"]):
        ref = read(root / "dev" / f"{i:03}.json.gz")
        if ref["game"] != g:
            raise ValueError("wrong development reference")
        for seat in (0, 1):
            cache = {}
            pair = []
            for k in POLICIES:
                folder = out / k
                folder.mkdir(exist_ok=True)
                f = folder / f"{i:03}-{seat}.json.gz"
                if not f.exists():
                    host = Host(
                        g["file"], g["pair"], "115", MODE, actor=root / "actor-paths"
                    )
                    try:
                        d = play(
                            Watch(host, segments=True),
                            g["seed"],
                            seat,
                            search.player(seat, k, cache),
                            ref,
                        )
                    finally:
                        host.close()
                    d.update(matchup=g, policy=k, plan=digest(out / "settings.json"))
                    audit(d, g, seat)
                    verify_scores(d, k, weights)
                    save(f, d)
                d = read(f)
                if d["policy"] != k or d["plan"] != digest(out / "settings.json"):
                    raise ValueError("wrong run")
                row = audit(d, g, seat)
                stats[k].update(verify_scores(d, k, weights))
                rows[k].append(row)
                results[str(f.relative_to(out))] = digest(f)
                print(
                    i,
                    seat,
                    k,
                    len(d["probes"]),
                    len(d["changes"]),
                    d["end"].get("winner"),
                    d["end"].get("error", "ok"),
                    d["seconds"],
                    flush=True,
                )
                pair.append(d)
            shared += common_prefix(*pair)
            changed += pair[0]["changes"] != pair[1]["changes"]
            for k, d in zip(POLICIES, pair, strict=True):
                if "error" in d["end"]:
                    continue
                name = f"{k}/{i:03}-{seat}.json.gz"
                folder = out / "verified" / k
                folder.mkdir(parents=True, exist_ok=True)
                marker = folder / f"{i:03}-{seat}.json"
                if not marker.exists():
                    verify(g, d)
                    marker.write_text(
                        json.dumps(dict(source=results[name], actor=digest("actor")))
                    )
                if load(marker) != dict(
                    source=results[name], actor=panel["checksums"]["actor"]
                ):
                    raise ValueError("unverified game")
                replays += 1
    outcome = {k: score(v) for k, v in rows.items()}

    def won(r):
        return int(not r["error"] and r["winner"] == r["seat"])

    effects = [won(a) - won(b) for a, b in zip(*rows.values(), strict=True)]
    summary = dict(
        plan=digest(out / "settings.json"),
        players=outcome,
        counts=stats,
        shared=shared,
        different=changed,
        added=effects.count(1),
        lost=effects.count(-1),
        comparison=interval(np.array(effects).reshape(-1, 2).mean(1)),
        replays=replays,
        files=results,
    )
    if replays + sum(r["outcomes"]["errors"] for r in outcome.values()) != 192:
        raise ValueError("missing outcomes")
    (out / "result.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(outcome, summary["comparison"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--register-only", action="store_true")
    run(**vars(p.parse_args()))
