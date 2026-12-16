"""Lock a validated player, run the unopened schedule, then independently replay it."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def digest(file):
    with Path(file).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def lock(path, value):
    """A resumed confirmation must use the same player, runner and schedule."""
    path = Path(path)
    try:
        with path.open("x") as f:
            json.dump(value, f, indent=2)
    except FileExistsError:
        if json.loads(path.read_text()) != value:
            raise ValueError("confirmation already assigned to another player")


def validate(root, selection, source, actor):
    chosen = json.loads((selection / "settings.json").read_text())
    validation = json.loads((selection / "audit.json").read_text())
    panel = root / "validation" / "settings.json"
    if (
        chosen["schedule"] != digest(panel)
        or validation["split"] != "validation"
        or validation["games"] != 2 * len(json.loads(panel.read_text())["games"])
        or validation["config"] != digest(selection / "settings.json")
    ):
        raise ValueError("requires a complete audited validation panel")
    cfg = chosen["cfg"]
    if cfg.get("memo") or cfg.get("legacy") or not cfg["watch"]:
        raise ValueError("requires an uncached streaming challenger")
    models = {
        "actor": actor,
        "position": root / "position.pt",
        "race": root / "race.pt",
        "texts": Path("texts.json"),
        "hand": root / "hand.pt",
        "dual": root / "dual.pt",
        "reversal": root / "reversal-38" / "reversal.json",
        "table": root / "table.pt",
        "rollforward": root / "rollforward.pt",
        "gate": root / "gate.json",
    }
    if cfg.get("windows") and (
        not all(k + "_sha256" in cfg for k in ("dual", "position", "race", "texts"))
        or "jepa_windows.py" not in cfg["code_sha256"]
    ):
        raise ValueError("unfrozen window evaluator")
    if cfg.get("hand_history"):
        models.update(
            history=root / "hand-refit/history.pt",
            history_fit=root / "hand-refit/settings.json",
            history_report=root / "hand-refit/result.json",
        )
        if not all(
            key + "_sha256" in cfg
            for key in ("history", "history_fit", "history_report", "texts")
        ) or not {
            "jepa_hand_game.py",
            "jepa_hand_player.py",
            "jepa_hand_sampler.py",
            "jepa_hand_context.py",
        } <= cfg["code_sha256"].keys():
            raise ValueError("unfrozen hand sampler")
    if cfg.get("value") in ("temporal", "temporal-far") and (
        "jepa_temporal.py" not in cfg["code_sha256"] or "position_sha256" not in cfg
    ):
        raise ValueError("unfrozen temporal evaluator")
    if cfg.get("value") == "reversal" and (
        not all(
            k + "_sha256" in cfg
            for k in ("dual", "position", "race", "reversal", "texts")
        )
        or not {"jepa_views.py", "jepa_reversal.py"} <= cfg["code_sha256"].keys()
    ):
        raise ValueError("unfrozen reversal evaluator")
    if cfg.get("transformer"):
        name = cfg["transformer"]
        if (
            Path(name).name != name
            or name in (".", "..")
            or "transformer_sha256" not in cfg
        ):
            raise ValueError("unfrozen card model")
        models["transformer"] = root / name / "model.pt"
    if cfg.get("impact"):
        name = cfg["impact"]
        if (
            "impact_sha256" not in cfg
            or "transformer" not in models
            or Path(name).name != name
            or name in (".", "..")
        ):
            raise ValueError("unfrozen impact head")
        models["impact"] = root / name / "impact.pt"
    if cfg.get("contrast"):
        name = cfg["contrast"]
        if (
            "contrast_sha256" not in cfg
            or "transformer" not in models
            or cfg.get("card_mode") != "leaf"
            or cfg.get("value") != "mix"
            or Path(name).name != name
            or name in (".", "..")
        ):
            raise ValueError("unfrozen comparison head")
        models["contrast"] = root / name / "contrast.npz"
    for key, value in cfg.items():
        if key.endswith("_sha256") and key != "code_sha256":
            if digest(models[key.removesuffix("_sha256")]) != value:
                raise ValueError("changed player asset: " + key)
    for file, expected in cfg["code_sha256"].items():
        if digest(source / file) != expected:
            raise ValueError("changed player source: " + file)
    return cfg


def run(root, selection, source, actor, out, workers, split="confirm"):
    if workers < 1:
        raise ValueError("invalid worker count")
    cfg = validate(root, selection, source, actor)
    sys.path.insert(0, str(source.resolve()))
    import jepa_match as frozen
    from jepa_campaign import settings, score
    from jepa_worlds import read, save, manifest, Host
    import torch

    if Path(frozen.__file__).resolve() != (source / "jepa_match.py").resolve():
        raise ValueError("the original search driver was not loaded")
    torch.set_num_threads(1)
    if split not in ("confirm", "confirm2"):
        raise ValueError("confirmation split required")
    refs = root / split
    panel = json.loads((refs / "settings.json").read_text())
    if (
        panel != settings(split)
        or list(refs.glob("*.json.gz"))
        or settings("validation")
        != json.loads((root / "validation" / "settings.json").read_text())
    ):
        raise ValueError("unexpected confirmation schedule or reference outcomes")
    games = panel["games"]
    audit = Path(__file__).with_name("jepa_campaign_report.py")
    freeze = dict(
        validation=digest(selection / "settings.json"),
        schedule=digest(refs / "settings.json"),
        runner=digest(__file__),
        auditor=digest(audit),
        source={p.name: digest(p) for p in sorted(source.glob("*.py"))},
        actor=digest(actor),
        games=len(games) * 2,
        minimum_wins=(len(games) * 14 + 9) // 10,
        output=out.name,
    )
    if not (out / "freeze.json").exists() and out.exists() and any(out.iterdir()):
        raise ValueError("unlocked output already contains files")
    model = frozen.TurnPlanner(root, cfg)
    lock(refs / "frozen.json", freeze)
    out.mkdir(parents=True, exist_ok=True)
    lock(out / "freeze.json", freeze)
    manifest(out, dict(schedule=freeze["schedule"], cfg=cfg))

    def duel(job):
        i, seat = divmod(job, 2)
        g = games[i]
        path = out / f"{i:03}-{seat}.json.gz"
        if not path.exists():
            native = Host(g["file"], g["pair"], "115", panel["mode"], actor=actor)
            try:
                host = (
                    frozen.Watch(native, segments=True)
                    if cfg.get("segments")
                    else frozen.Watch(native)
                )
                # The archive owns all action selection. No references or
                # outcomes from earlier games are supplied to the player.
                record = frozen.play(host, g["seed"], seat, model.new(seat))
                record["matchup"] = g
            finally:
                native.close()
            save(path, record)
        x = read(path)
        if x["matchup"] != g or x["seed"] != g["seed"] or x["seat"] != seat:
            raise ValueError("wrong archived duel")
        return dict(
            game=i,
            seed=x["seed"],
            seat=seat,
            format=g["format"],
            winner=x["end"].get("winner"),
            error=x["end"].get("error"),
            changes=len(x["changes"]),
            probes=len(x["probes"]),
            paired=x["cost"].get("paired", 0),
            seconds=x["seconds"],
        )

    with ThreadPoolExecutor(workers) as pool:
        rows = list(pool.map(duel, range(2 * len(games))))
    if len(rows) != freeze["games"]:
        raise ValueError("missing games")
    report = score(rows)
    report.update(
        {name: sum(r[name] for r in rows) for name in ["changes", "probes", "paired"]}
    )
    report.update(
        help=None,
        harm=None,
        verified=False,
        target_met=report["outcomes"]["wins"] >= freeze["minimum_wins"],
    )
    with (out / "games.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    result = out / "result.json"
    result.write_text(json.dumps(report, indent=2) + "\n")
    # Run a fresh interpreter with the independent auditor. This also
    # verifies archives whose original driver only replayed changed games.
    subprocess.run(
        [
            sys.executable,
            "-B",
            str(audit),
            str(refs),
            str(out),
            "--verify-all",
            "--workers",
            str(workers),
        ],
        check=True,
    )
    check = json.loads((out / "audit.json").read_text())
    if check["target_met"] != report["target_met"] or check["native_replays"] != len(
        rows
    ) - report["outcomes"].get("errors", 0):
        raise ValueError("incomplete independent replay")
    report["verified"] = True
    result.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for field in ("root", "selection", "source", "actor", "out"):
        p.add_argument(field, type=Path)
    p.add_argument("--workers", type=int, default=6)
    p.add_argument("--split", choices=("confirm", "confirm2"), default="confirm")
    run(**vars(p.parse_args()))
