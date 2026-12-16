"""Matched complete development games with adaptive depth and native prefix checks."""

from pathlib import Path
import json, sys, time
from collections import Counter
import numpy as np
import torch
from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_frontier import check, load
from jepa_match import Watch, play
from jepa_extension_player import Selective, POLICY, common, audit_trace
from jepa_path_player import Search, verify, BUDGET, MARGIN, FLOOR
from jepa_report import interval
from jepa_views import evidence
from jepa_wide_duels import replay, cpu, outcome, boundaries
from jepa_worlds import Host, MODE, read, save, manifest

HERE = Path(__file__).resolve().parent
CONTROL = "static-5"


def register(a, out):
    panel = settings("development")
    base = a / "path-duels/settings.json"
    old = load(base)
    source = a / "extension"
    native = a / "extension-native"
    study = load(source / "result.json")
    config = load(source / "settings.json")
    test = load(native / "result.json")
    newactor = a / "actor-extend"
    tested = load(native / "settings.json")
    check(
        load(a / "dev/settings.json") == panel
        and len(panel["games"]) == 48
        and old["development"] == digest(a / "dev/settings.json")
        and old["baseline"] == panel["checksums"],
        "wrong schedule",
    )
    check(
        old["models"] == evidence(a)
        and old["weights"]
        == config["control"]
        == digest(a / "path-fit-38/weights/settings.json")
        and old["mode"] == MODE
        and CONTROL in old["policies"]
        and (
            old["margin"],
            old["minimum"],
            old["budget"],
            old["required"],
            old["attempts"],
        )
        == (MARGIN, FLOOR, BUDGET, 2, 4),
        "different control",
    )
    for key, h in old["source"].items():
        check(digest(a / "v59" / key) == h, "modified control")
        if key not in ("cantrip_lab.rs", "jepa_path_player.py"):
            check(digest(HERE / key) == h, "different shared code " + key)
    check(
        study["plan"] == digest(source / "settings.json")
        and study["weights"] == digest(source / "weights/settings.json")
        and load(source / "audit.json")["report"] == digest(source / "result.json"),
        "unverified timing study",
    )
    check(
        test["plan"] == digest(native / "settings.json")
        and tested["actor"] == digest(newactor)
        and len(test["checks"]) == 3
        and sum(r["leaves"] for r in test["checks"]) == 63,
        "missing nine-turn fixtures",
    )
    for row in test["checks"]:
        check(digest(native / row["file"]) == row["sha"], "changed fixture")
    for key, h in {**config["code"], **tested["code"]}.items():
        check(digest(HERE / key) == h, "wrong source " + key)
    files = (
        set(old["source"])
        | set(config["code"])
        | set(tested["code"])
        | {
            "jepa_extension_duels.py",
            "jepa_extension_player.py",
            "jepa_wide_duels.py",
            "jepa_frontier.py",
            "jepa_extension_audit.py",
        }
    )
    manifest(
        out,
        dict(
            development=old["development"],
            models=old["models"],
            control=digest(base),
            control_policy=CONTROL,
            actor=digest(newactor),
            replay=digest("actor"),
            mode=MODE,
            policy=POLICY,
            margin=MARGIN,
            floor=FLOOR,
            budget=BUDGET,
            required=2,
            attempts=4,
            study=digest(source / "audit.json"),
            weights=study["weights"],
            native=digest(native / "result.json"),
            source={f: digest(HERE / f) for f in sorted(files)},
            comparison="Both policies versus v115, same 48 development deals with seats swapped. Score wins only, bootstrap whole deals. Recompute decisions and replay all candidate games in original v115 actor. No shared cache.",
        ),
    )
    return (
        panel,
        load(source / "weights/settings.json")["model"],
        load(a / "path-fit-38/weights/settings.json")["models"][CONTROL],
    )


def match(a, out, search, g, i, s, plan):
    file = f"{i:03}-{s}.json.gz"
    dest = out / file
    if not dest.exists():
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "changed reference")
        start = cpu()
        host = Host(g["file"], g["pair"], "115", MODE, actor=a / "actor-extend")
        try:
            d = play(
                Watch(host, segments=True), g["seed"], s, Selective(search, s), ref
            )
        finally:
            host.close()
        d.update(plan=plan, policy=POLICY, matchup=g, seconds_cpu=cpu() - start)
        audit(d, g, s)
        audit_trace(d, search.weights)
        save(dest, d)
    d = read(dest)
    check(d["plan"] == plan and d["policy"] == POLICY, "different player")
    row = audit(d, g, s)
    counts = audit_trace(d, search.weights)
    print(
        "played",
        i,
        s,
        row["winner"],
        row["error"],
        round(d["seconds_cpu"], 1),
        dict(counts),
        flush=True,
    )
    stamp = out / "verified" / f"{i:03}-{s}.json"
    header = dict(game=digest(dest), actor=digest("actor"), plan=plan)
    if not stamp.exists():
        result = replay(g, d)
        tmp = stamp.with_suffix(".tmp")
        tmp.write_text(json.dumps(dict(**header, check=result), indent=2) + "\n")
        tmp.replace(stamp)
    record = load(stamp)
    check(
        all(record[k] == v for k, v in header.items())
        and record["check"]["prompts"] == d["prompts"]
        and record["check"]["menus"] == len(d["probes"])
        and all(
            record["check"]["outcome"].get(k) == d["end"].get(k)
            for k in ("winner", "turn", "life", "error")
        ),
        "different replay",
    )
    print("verified", i, s, record["check"], flush=True)
    return d, row, counts, dict(game=header["game"], replay=digest(stamp))


def run(a, register_only=False):
    torch.set_num_threads(1)
    out = a / "extend-dev"
    if not register_only:
        check((out / "settings.json").exists(), "register first")
    panel, weights, ref = register(a, out)
    if register_only:
        return
    search = Search(a, weights)
    plan = digest(out / "settings.json")
    (out / "verified").mkdir(exist_ok=True)
    games, baseline = [], []
    files = {}
    counts = Counter()
    for i, g in enumerate(panel["games"]):
        for s in (0, 1):
            file = f"{i:03}-{s}.json.gz"
            source = a / "path-duels" / CONTROL / file
            if not source.exists():
                print("waiting for matched game", i, s, flush=True)
            while not source.exists():
                time.sleep(30)
            old = read(source)
            check(
                old["policy"] == CONTROL
                and old["plan"] == digest(a / "path-duels/settings.json"),
                "changed control",
            )
            baseline.append(audit(old, g, s))
            verify(old, CONTROL, ref)
            d, row, work, record = match(a, out, search, g, i, s, plan)
            games.append(row)
            counts.update(work)
            counts["common_samples"] += common(d, old)
            counts["control_turns"] += boundaries(old)
            counts["different_moves"] += int(d["changes"] != old["changes"])
            counts["seconds_cpu"] += d["seconds_cpu"]
            files[file] = dict(**record, control=digest(source))
    check(len(files) == 96, "incomplete development study")
    diff = [outcome(x) - outcome(y) for x, y in zip(games, baseline, strict=True)]
    report = dict(
        plan=plan,
        files=files,
        player=score(games),
        control=score(baseline),
        gained=diff.count(1),
        lost=diff.count(-1),
        comparison=interval(np.asarray(diff).reshape(-1, 2).mean(1)),
        counts=counts,
    )
    (out / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")
    print(report["player"], report["comparison"])


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
