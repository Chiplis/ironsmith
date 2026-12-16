"""Pair the archived guide with a replica trained without latent prediction."""

import argparse
from pathlib import Path
import json
from tempfile import TemporaryDirectory
import time
import numpy as np

from jepa_features import digest
from jepa_campaign_report import interval, run
from jepa_worlds import read


def check_pair(game, seat, a, b):
    """v6 identifies a recording by schedule, unique seed and seat."""
    for d in (a, b):
        if (
            d.get("matchup", game) != game
            or d["seat"] != seat
            or d["seed"] != game["seed"]
        ):
            raise ValueError("not a matched game")


def verified_copy(refs, folder, workers, emitted=None):
    """Replay both players without rewriting the archived validation audit."""
    with TemporaryDirectory() as temp:
        scratch = Path(temp)
        for name in [
            "settings.json",
            "result.json",
            *(p.name for p in folder.glob("*.json.gz")),
        ]:
            (scratch / name).symlink_to((folder / name).resolve())
        run(refs, scratch, workers, emitted is None)
        result = json.loads((scratch / "audit.json").read_text())
    if emitted is not None:
        if result["native_replays"] != 0 or result != dict(emitted, native_replays=0):
            raise ValueError("emitted replay report differs from recomputed audit")
        result = emitted
    if result["native_replays"] + result["outcomes"].get("errors", 0) != 118:
        raise ValueError("missing replay")
    return result


def report(root, workers, follow=False, recover_legacy=False):
    original = root / "guide-long"
    control = root / "guide-control-check"
    archive = root / "no-latent"
    fit = json.loads((archive / "ablation.json").read_text())
    if fit["original"] != digest(original / "settings.json") or fit["reproduced"] != 7:
        raise ValueError("wrong guide checkpoint")
    if fit["code"] != digest(Path(__file__).with_name("jepa_guide_control.py")):
        raise ValueError("unknown ablation code")

    def common(folder, models):
        cfg = json.loads((folder / "settings.json").read_text())
        for k in ("position", "race"):
            path = models / f"{k}.pt"
            if digest(path) != cfg["cfg"].pop(f"{k}_sha256") or (
                models == archive and fit["control"][path.name] != digest(path)
            ):
                raise ValueError("changed evaluators")
        return cfg

    cfg = common(original, root)
    if (
        cfg != common(control, archive)
        or cfg["schedule"] != digest(root / "validation/settings.json")
        or cfg["cfg"]["actor_sha256"] != digest(root / "actor-guide")
    ):
        raise ValueError("different policies or schedules")
    for name, sha in cfg["cfg"]["code_sha256"].items():
        if digest(root / "v6" / name) != sha:
            raise ValueError("changed guide")
    if len(fit["training"]) != 192 or any(
        digest("teacher/%04d.json.gz" % i) != fit["training"][str(i)]
        for i in range(192)
    ):
        raise ValueError("different teacher trajectories")
    if follow:
        while not (control / "result.json").is_file():
            time.sleep(30)
    changed = 0
    delta = []
    panel = json.loads((root / "validation/settings.json").read_text())
    if (
        panel["split"] != "validation"
        or len(panel["games"]) != 59
        or len({g["seed"] for g in panel["games"]}) != 59
    ):
        raise ValueError("expected a unique validation schedule")
    for i, g in enumerate(panel["games"]):
        if read(root / "validation" / f"{i:03}.json.gz")["game"] != g:
            raise ValueError("unmatched reference")
        for seat in (0, 1):
            f = f"{i:03}-{seat}.json.gz"
            a, b = read(original / f), read(control / f)
            check_pair(g, seat, a, b)
            changed += a["changes"] != b["changes"]
            delta.append(
                int(a["end"].get("winner") == seat)
                - int(b["end"].get("winner") == seat)
            )
    provenance = {}
    reports = (None, None)
    if recover_legacy:
        from jepa_guide_legacy import recover

        reports, provenance = recover(root, follow)
    audits = {}
    for folder, emitted in zip((original, control), reports, strict=True):
        audits[folder.name] = verified_copy(
            root / "validation", folder, workers, emitted
        )
    result = dict(
        replay_provenance=provenance,
        scope="Paired validation on the schedule used to select Guide Long. No independent confirmation.",
        code=digest(__file__),
        ablation=digest(archive / "ablation.json"),
        replay_actor=digest("actor"),
        audits=audits,
        games=len(delta),
        different_moves=changed,
        added_wins=delta.count(1),
        lost_wins=delta.count(-1),
        effect="original minus control",
        **interval(np.array(delta).reshape(-1, 2).mean(1)),
    )
    wins = [audits[p.name]["outcomes"].get("wins", 0) for p in (original, control)]
    if len(delta) != 118 or sum(delta) != wins[0] - wins[1]:
        raise ValueError("paired win counts disagree")
    for key, data in [("audit", audits[control.name]), ("comparison", result)]:
        dest = control / (key + ".json")
        if dest.exists():
            prior = json.loads(dest.read_text())
            if key == "comparison":
                prior.pop("replay_provenance", None)
            if prior != {k: v for k, v in data.items() if k != "replay_provenance"}:
                raise ValueError("conflicting comparison")
        else:
            tmp = dest.with_suffix(".tmp")
            tmp.write_text(json.dumps(data, indent=2) + "\n")
            tmp.replace(dest)
    print(result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--follow", action="store_true")
    p.add_argument(
        "--recover-legacy",
        action="store_true",
        help="Consume the two completed native replay reports from the pinned v107 run",
    )
    report(**vars(p.parse_args()))
