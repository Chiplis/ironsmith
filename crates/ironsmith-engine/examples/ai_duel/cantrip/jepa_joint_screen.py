"""Compare per-rival screening to switch-9 on the same development seats."""

from collections import Counter
from pathlib import Path
import json, sys, time

import numpy as np
import torch

from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_frontier import check, load
from jepa_path_player import BUDGET, FLOOR, MARGIN, Search, pick
from jepa_triage import extend
from jepa_triage_duels import checked
from jepa_triage_player import Broad, POLICY, audit_game
from jepa_report import interval
from jepa_views import evidence
from jepa_wide_duels import outcome
from jepa_worlds import manifest, read

HERE = Path(__file__).resolve().parent


def register(a, out):
    p = a / "triage-dev/settings.json"
    cfg = load(p)
    panel = settings("development")
    check(
        panel == load(a / "dev/settings.json")
        and len(panel["games"]) == 48
        and cfg["schedule"] == digest(a / "dev/settings.json")
        and cfg["actor"] == digest(a / "actor-extend")
        and cfg["replay"] == digest("actor")
        and cfg["models"] == evidence(a)
        and cfg["controller"] == digest(a / "extension/weights/settings.json")
        and cfg["screen"] == digest(a / "triage/weights/settings.json")
        and (
            cfg["policy"],
            cfg["margin"],
            cfg["floor"],
            cfg["budget"],
            cfg["required"],
            cfg["attempts"],
        )
        == (POLICY, MARGIN, FLOOR, BUDGET, 2, 4),
        "unmatched parent",
    )
    for k, h in cfg["source"].items():
        check(digest(a / "v66" / k) == h, "changed parent " + k)
        if k not in ("jepa_triage.py", "test_jepa_triage.py"):
            check(digest(HERE / k) == h, "changed shared code " + k)
    weights = dict(
        controller=load(a / "extension/weights/settings.json")["model"],
        screen=load(a / "triage/weights/settings.json")["rules"]["switch"],
    )
    check(
        "gate" not in weights["screen"] and weights["screen"]["rule"] == "switch",
        "wrong screen",
    )
    manifest(
        out,
        dict(
            policy="joint-switch-9",
            parent=digest(p),
            schedule=cfg["schedule"],
            source={
                f.name: digest(f) for f in HERE.iterdir() if f.suffix in (".rs", ".py")
            },
            primary="48 development deals, both seats. Difference in outright wins against v115 vs switch-9. Paired deal bootstrap. Errors and draws are non-wins.",
            secondary="Count simulated turns and callbacks. Reuse a verified parent only if the choices and skipped turns are identical. Recompute all votes. Fresh play and native replay at any divergence. No CPU comparison.",
            exploratory="The first two seats informed the fix. This is a development comparison only.",
        ),
    )
    return panel, weights


def old_plan(weights):
    return dict(weights, screen=dict(weights["screen"], gate="legacy"))


def limit_trace(t, screen):
    """The first checkpoint was scored in isolation before any continuation."""
    if not t["preview"]:
        return t
    prefix = dict(
        x=[row[:1] for row in t["x"]],
        end=[row[:1] for row in t["end"]],
        work=t["work"][:1],
        stopped=None,
        preview=True,
    )
    keep = extend(
        np.asarray(prefix["x"])[None], np.asarray(prefix["end"])[None], screen
    )[0]
    if keep:
        check(len(t["work"]) > 1, "corrected screen cannot add a search")
        return t
    return prefix


def rescore(d, weights):
    """Require the exact same observations. Stop before using any divergent suffix."""
    costs = Counter()
    probes = []
    pruned = []
    for p in d["probes"]:
        trials = []
        choices = p["choices"]
        for trial in p["trials"]:
            if pick(trials, choices) is not None:
                break
            if "error" in trial:
                costs[trial["error"]] += 1
                trials.append(trial)
                continue
            old = trial["trace"]
            t = limit_trace(old, weights["screen"])
            if len(t["work"]) < len(old["work"]):
                pruned.append(p["index"])
            values = Broad.rate(t, len(choices), POLICY, weights)
            trials.append(dict(salt=trial["salt"], trace=t, values=values.tolist()))
            costs["paired"] += 1
            if t["stopped"]:
                costs["truncated"] += 1
        chosen = pick(trials, choices)
        check(chosen is not None, "missing sample")
        # Omitting a long-window error can expose more menus in this turn.
        if chosen != p["chosen"] or any(
            r.get("error") == "long priority window" for r in p["trials"][len(trials) :]
        ):
            return None, pruned, p["index"]
        if chosen != choices[0]:
            costs["overrides"] += 1
        probes.append(dict(p, chosen=chosen, trials=trials))
    return dict(d, probes=probes, cost=costs), pruned, None


def parent(a, i, s, g, plan, weights):
    base = a / "triage-dev"
    file = base / f"{i:03}-{s}.json.gz"
    stamp = base / "verified" / f"{i:03}-{s}.json"
    info = load(stamp)
    d = read(file)
    result = info["replay"]
    check(
        d["plan"] == plan
        and d["policy"] == POLICY
        and d["matchup"] == g
        and info["actor"] == digest("actor")
        and info["game"] == digest(file)
        and result["prompts"] == d["prompts"]
        and result["menus"] == len(d["probes"])
        and all(
            result["outcome"].get(k) == d["end"].get(k)
            for k in ("winner", "life", "turn", "error")
        ),
        "unverified parent",
    )
    row = audit(d, g, s)
    cost = audit_game(d, old_plan(weights))
    return d, row, cost, dict(game=info["game"], replay=digest(stamp))


def record(file, obj):
    if file.exists():
        check(load(file) == obj, "changed record")
        return
    tmp = file.with_suffix(".tmp")
    tmp.write_text(json.dumps(obj, indent=2) + "\n")
    tmp.replace(file)


def run(a, register_only=False, follow=False):
    torch.set_num_threads(1)
    out = a / "joint-screen"
    check(register_only or (out / "settings.json").exists(), "register before play")
    panel, weights = register(a, out)
    if register_only:
        return
    sha = digest(out / "settings.json")
    plan = load(out / "settings.json")["parent"]
    (out / "verified").mkdir(exist_ok=True)
    search = None
    work, previous = Counter(), Counter()
    games, control = [], []
    files = {}
    reruns = 0
    for i, g in enumerate(panel["games"]):
        for s in (0, 1):
            name = f"{i:03}-{s}.json"
            while not (a / "triage-dev/verified" / name).exists():
                if not follow:
                    print("awaiting", name)
                    return
                time.sleep(30)
            d, base, old, source = parent(a, i, s, g, plan, weights)
            corrected, pruned, divergence = rescore(d, weights)
            if corrected is None:
                reruns += 1
                if search is None:
                    search = Search(a, weights)
                row, cost, replay = checked(a, out, i, s, g, search, sha)
                del cost["seconds_cpu"]
            else:
                row = audit(corrected, g, s)
                cost = audit_game(corrected, weights)
                check(
                    row == base
                    and cost["turns"] <= old["turns"]
                    and cost["callbacks"] <= old["callbacks"],
                    "inconsistent reuse",
                )
                replay = None
            path = out / name
            record(
                path,
                dict(
                    plan=sha,
                    source=source,
                    rerun=replay,
                    first_divergence=divergence,
                    pruned_prefix=pruned,
                    player=row,
                    control=base,
                    work=cost,
                    previous=old,
                ),
            )
            files[name] = digest(path)
            games.append(row)
            control.append(base)
            work.update(cost)
            previous.update(old)
            print(
                name,
                pruned,
                divergence,
                "turns",
                old["turns"],
                cost["turns"],
                "callbacks",
                old["callbacks"],
                cost["callbacks"],
                flush=True,
            )
    delta = [outcome(x) - outcome(y) for x, y in zip(games, control, strict=True)]
    check(len(delta) == len(files) == 96, "missing game")
    result = dict(
        plan=sha,
        files=files,
        player=score(games),
        control=score(control),
        work=work,
        previous=previous,
        reruns=reruns,
        gained=delta.count(1),
        lost=delta.count(-1),
        comparison=interval(np.array(delta).reshape(-1, 2).mean(1)),
    )
    record(out / "result.json", result)
    print(result["player"], result["comparison"])


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv, "--follow" in sys.argv)
