"""Freeze the full-game comparison separately from the held-out prediction test."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

from jepa_campaign import settings
from jepa_campaign_report import run as audit
from jepa_features import digest
from jepa_scale import RUNS, check_models
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
FLAGS = "--split development --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --workers 1 --card-mode paired".split()
ARMS = {"control": "scale-control-dev", "jepa": "scale-jepa-dev"}


def read(path):
    return json.loads(path.read_text())


def register(root):
    training = root / "scale-38x25/settings.json"
    plan = read(training)
    models = plan["models"]
    if (
        plan["names"] != RUNS
        or models["jepa"]["weight"] != 1
        or dict(models["jepa"], weight=0) != models["control"]
        or any(digest(HERE / k) != v for k, v in plan["source"].items())
    ):
        raise ValueError("changed matched training plan")
    dev = root / "dev/settings.json"
    panel = settings("development")
    if panel != read(dev) or len(panel["games"]) != 48:
        raise ValueError("unexpected development schedule")
    spec = dict(
        training=digest(training),
        schedule=digest(dev),
        models=RUNS,
        arms=ARMS,
        flags=FLAGS,
        primary="JEPA minus control outright win rate against v115",
        games=96,
        cluster="deal with both seats",
        errors="count as non-wins",
        source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
        actor=digest(root / "actor-segments"),
        opponent=digest("actor"),
        teacher=digest("v115.json"),
        position=digest(root / "position.pt"),
        texts=digest("texts.json"),
        names=digest("names.json"),
    )
    manifest(root / "scale-duels-38x25", spec)
    return spec, plan


def paired(spec, hashes, arms):
    common = []
    for arm in ARMS:
        item = arms[arm]
        cfg = dict(item["cfg"])
        if (
            item["schedule"] != spec["schedule"]
            or cfg.pop("transformer") != RUNS[arm]
            or cfg.pop("transformer_sha256") != hashes[arm]
            or cfg["actor_sha256"] != spec["actor"]
            or cfg["position_sha256"] != spec["position"]
            or cfg["texts_sha256"] != spec["texts"]
            or cfg["card_mode"] != "paired"
            or any(spec["source"].get(k) != v for k, v in cfg["code_sha256"].items())
        ):
            raise ValueError("unregistered player")
        common.append(cfg)
    if common[0] != common[1] or hashes["jepa"] == hashes["control"]:
        raise ValueError("unmatched search or identical checkpoints")


def run(root, register_only):
    out = root / "scale-duels-38x25"
    if not register_only and not (out / "settings.json").is_file():
        raise ValueError("register before comparing the players")
    spec, plan = register(root)
    if register_only:
        print("Registered", digest(out / "settings.json"))
        return
    _, hashes = check_models(root, plan)
    manifest(out / "weights", dict(models=hashes, plan=digest(out / "settings.json")))
    arms = {}
    reports = {}
    for arm, name in ARMS.items():
        folder = root / name
        subprocess.run(
            [
                sys.executable,
                "-Bu",
                HERE / "jepa_match.py",
                root,
                folder,
                *FLAGS,
                "--transformer",
                RUNS[arm],
            ],
            check=True,
        )
        arms[arm] = read(folder / "settings.json")
        versus = None
        if arm == "jepa":
            paired(spec, hashes, arms)
            versus = [root / ARMS["control"]]
        audit(root / "dev", folder, 1, True, versus)
        report = read(folder / "audit.json")
        if (
            report["games"] != spec["games"]
            or report["split"] != "development"
            or report["native_replays"] + report["outcomes"].get("errors", 0)
            != spec["games"]
        ):
            raise ValueError("incomplete replay")
        reports[arm] = report
    register(root)
    delta = reports["jepa"]["contrasts"][0]
    wins = {arm: r["outcomes"].get("wins", 0) for arm, r in reports.items()}
    if wins["jepa"] - wins["control"] != delta["gained"] - delta["lost"]:
        raise ValueError("unpaired outcomes")
    result = dict(
        schedule=digest(out / "settings.json"),
        models=hashes,
        reports={k: digest(root / n / "audit.json") for k, n in ARMS.items()},
        wins=wins,
        paired=delta,
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--register", dest="register_only", action="store_true")
    run(**vars(p.parse_args()))
