"""Measure the first-turn switch screen in both seats against the fixed opponent."""

from collections import Counter
from pathlib import Path
import json, sys, time
import numpy as np
import torch
from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_extension_player import audit_trace, POLICY as CONTROL
from jepa_frontier import check, load
from jepa_features import digest
from jepa_match import play, Watch
from jepa_path_player import Search, MARGIN, FLOOR, BUDGET
from jepa_report import interval
from jepa_triage_player import POLICY, Broad, audit_game
from jepa_views import evidence
from jepa_wide_duels import cpu, replay, outcome
from jepa_worlds import Host, MODE, manifest, read, save

HERE = Path(__file__).resolve().parent


def register(a, out):
    root = a / "triage"
    cfg = load(a / "extend-dev/settings.json")
    result = load(root / "result.json")
    specs = load(root / "settings.json")
    panel = settings("development")
    check(
        cfg["development"] == digest(a / "dev/settings.json")
        and panel == load(a / "dev/settings.json")
        and len(panel["games"]) == 48,
        "unmatched schedule",
    )
    check(
        cfg["weights"]
        == digest(a / "extension/weights/settings.json")
        == specs["models"][0]
        and cfg["actor"] == digest(a / "actor-extend")
        and cfg["replay"] == digest("actor")
        and cfg["models"] == evidence(a),
        "different actor",
    )
    check(
        (
            cfg["mode"],
            cfg["margin"],
            cfg["floor"],
            cfg["policy"],
            cfg["budget"],
            cfg["required"],
            cfg["attempts"],
        )
        == (MODE, MARGIN, FLOOR, CONTROL, BUDGET, 2, 4),
        "different budget",
    )
    for name, h in cfg["source"].items():
        check(digest(a / "v63" / name) == h, "changed opponent source")
        if name not in (
            "jepa_wide_duels.py",
            "jepa_path_player.py",
            "jepa_extension_player.py",
        ):
            check(digest(HERE / name) == h, "changed shared file " + name)
    check(
        result["weights"] == digest(root / "weights/settings.json")
        and result["plan"] == digest(root / "settings.json")
        and digest(root / "result.json") == load(root / "audit.json")["source"],
        "unaudited screen",
    )
    for name, h in specs["code"].items():
        check(digest(HERE / name) == h, "changed feature code")
    screen = load(root / "weights/settings.json")["rules"]["switch"]
    check(
        screen["rule"] == "switch" and result["methods"]["switch"]["within_budget"],
        "wrong gate",
    )
    plan = dict(
        controller=load(a / "extension/weights/settings.json")["model"], screen=screen
    )
    manifest(
        out,
        dict(
            schedule=cfg["development"],
            actor=cfg["actor"],
            replay=cfg["replay"],
            controller=cfg["weights"],
            screen=result["weights"],
            models=cfg["models"],
            baseline=digest(a / "extend-dev/settings.json"),
            policy=POLICY,
            control=CONTROL,
            margin=MARGIN,
            floor=FLOOR,
            budget=BUDGET,
            required=2,
            attempts=4,
            source={
                p.name: digest(p) for p in HERE.iterdir() if p.suffix in (".rs", ".py")
            },
            primary="Paired difference in outright wins against v115 versus selective-9 over 48 development deals and both seats. Bootstrap deals. Count errors and draws as non-wins. Replay with original actor and check each live menu.",
            secondary="Compare CPU seconds excluding replays, callbacks and active turns. No cache sharing. First valid sample only uses the switch rule. Second uses the unchanged depth controller.",
        ),
    )
    return panel, plan


def checked(a, store, i, s, g, search, sha):
    name = f"{i:03}-{s}.json.gz"
    file = store / name
    if not file.exists():
        teacher = read(a / "dev" / f"{i:03}.json.gz")
        check(teacher["game"] == g, "wrong reference")
        start = cpu()
        host = Host(g["file"], g["pair"], "115", MODE, actor=a / "actor-extend")
        try:
            d = play(
                Watch(host, segments=True), g["seed"], s, Broad(search, s), teacher
            )
        finally:
            host.close()
        d.update(plan=sha, policy=POLICY, matchup=g, seconds_cpu=cpu() - start)
        audit(d, g, s)
        audit_game(d, search.weights)
        save(file, d)
    data = read(file)
    check(data["policy"] == POLICY and data["plan"] == sha, "different settings")
    row = audit(data, g, s)
    counts = audit_game(data, search.weights)
    counts["seconds_cpu"] += data["seconds_cpu"]
    print("game", i, s, row["winner"], row["error"], dict(counts), flush=True)
    stamp = store / "verified" / f"{i:03}-{s}.json"
    if not stamp.exists():
        review = replay(g, data, menu=Broad.options)
        tmp = stamp.with_suffix(".tmp")
        tmp.write_text(
            json.dumps(
                dict(actor=digest("actor"), game=digest(file), replay=review), indent=2
            )
            + "\n"
        )
        tmp.replace(stamp)
    verify = load(stamp)
    info = verify["replay"]
    check(
        verify["actor"] == digest("actor")
        and verify["game"] == digest(file)
        and info["prompts"] == data["prompts"]
        and info["menus"] == len(data["probes"])
        and all(
            data["end"].get(k) == info["outcome"].get(k)
            for k in ("winner", "life", "turn", "error")
        ),
        "changed replay",
    )
    print("verified", i, s, info, flush=True)
    return row, counts, dict(game=verify["game"], replay=digest(stamp))


def run(a, register_only):
    torch.set_num_threads(1)
    out = a / "triage-dev"
    check(register_only or (out / "settings.json").exists(), "register before play")
    panel, weights = register(a, out)
    if register_only:
        return
    plan = digest(out / "settings.json")
    spec = load(out / "settings.json")
    search = Search(a, weights)
    (out / "verified").mkdir(exist_ok=True)
    games, baseline = [], []
    work, previous = Counter(), Counter()
    files = {}
    for i, g in enumerate(panel["games"]):
        for s in (0, 1):
            name = f"{i:03}-{s}.json.gz"
            row, cost, entry = checked(a, out, i, s, g, search, plan)
            games.append(row)
            work.update(cost)
            old = a / "extend-dev" / name
            stamp = a / "extend-dev/verified" / f"{i:03}-{s}.json"
            while not stamp.exists():
                time.sleep(20)
            ctrl = read(old)
            check(
                ctrl["plan"] == spec["baseline"]
                and ctrl["policy"] == CONTROL
                and load(stamp)["game"] == digest(old),
                "wrong control",
            )
            baseline.append(audit(ctrl, g, s))
            previous.update(audit_trace(ctrl, weights["controller"]))
            previous["seconds_cpu"] += ctrl["seconds_cpu"]
            files[name] = dict(**entry, control=digest(old), check=digest(stamp))
    delta = [outcome(x) - outcome(y) for x, y in zip(games, baseline, strict=True)]
    check(len(delta) == len(files) == 96, "missing games")
    result = dict(
        plan=plan,
        files=files,
        player=score(games),
        control=score(baseline),
        work=work,
        previous=previous,
        gained=delta.count(1),
        lost=delta.count(-1),
        comparison=interval(np.asarray(delta).reshape(-1, 2).mean(1)),
    )
    (out / "result.tmp").write_text(json.dumps(result, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")
    print(result["player"], result["comparison"])


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
