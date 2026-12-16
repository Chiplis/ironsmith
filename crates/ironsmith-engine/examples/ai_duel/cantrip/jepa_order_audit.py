"""Reconcile the latest development runs by deal and quantify exposure to first-draw stopping."""

from pathlib import Path
from collections import Counter
import json, sys, gzip, hashlib
import numpy as np

CONTROL = "resources-segments"
RECENT = ("windows-dev", "temporal-dev", "views-guide-dev", "scale-control-dev")


def check(test, why):
    if not test:
        raise ValueError(why)


def read(p):
    with gzip.open(p) if p.suffix == ".gz" else p.open("rb") as f:
        return json.load(f)


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def audit(a):
    files = {}

    def get(name):
        f = a / name
        files[name] = sha(f)
        return read(f)

    plan = get("dev/settings.json")
    check(plan["split"] == "development" and len(plan["games"]) == 48, "wrong split")
    old = get("frontier/result.json")
    old_cfg = get("frontier/settings.json")
    check(
        old_cfg["inputs"]["dev/settings.json"] == files["dev/settings.json"]
        and old["summary"]["unresolved"] == 19,
        "wrong frontier",
    )

    def field(i, s):
        return f"{i:03}-{s}"

    order = [field(i, s) for i in range(48) for s in (0, 1)]
    prior = {field(r["deal"], r["seat"]): r for r in old["rows"]}
    check(sorted(prior) == order and len(old["rows"]) == 96, "missing original seat")
    runs = {}
    residual = {k for k in prior if not prior[k]["wins"]}
    check(len(residual) == 19, "wrong residual")
    screen = Counter()
    by_game = {}
    for name in (CONTROL, *RECENT):
        cfg = get(name + "/settings.json")
        result = get(name + "/result.json")
        evidence = get(name + "/audit.json")
        check(
            cfg["schedule"] == files["dev/settings.json"]
            and evidence["config"] == files[name + "/settings.json"]
            and result["games"] == evidence["games"] == 96
            and evidence["split"] == "development",
            "wrong schedule",
        )
        if name != CONTROL:
            check(
                evidence["native_replays"]
                == 96 - evidence["outcomes"].get("errors", 0),
                "incomplete native replay",
            )
        stats = Counter()
        runs[name] = {}
        for i, g in enumerate(plan["games"]):
            check(
                g["file"] == "train.json" and g["seed"] == 140000000 + i * 101,
                "not development",
            )
            for s in (0, 1):
                k = field(i, s)
                d = get(name + "/" + k + ".json.gz")
                check(
                    d["seed"] == g["seed"]
                    and d["seat"] == s
                    and d.get("matchup", g) == g,
                    "changed deal",
                )
                e = d["end"]
                check(("winner" in e) != ("error" in e), "ambiguous ending")
                win = e.get("winner") == s
                stats[
                    (
                        "wins"
                        if win
                        else (
                            "errors"
                            if "error" in e
                            else "draws" if e["winner"] is None else "losses"
                        )
                    )
                ] += 1
                signature = [
                    (m["index"], m["choice"], m["observation"]) for m in d["changes"]
                ]
                runs[name][k] = (int(win), signature)
                if name != CONTROL:
                    continue
                check(win == (CONTROL in prior[k]["wins"]), "old control changed")
                c = Counter()
                for p in d["probes"]:
                    c["all"] += 1
                    ok = [t for t in p["trials"] if "values" in t]
                    if not ok:
                        c["empty"] += 1
                        continue
                    if len(ok) > 1:
                        c["multiple"] += 1
                        continue
                    c["one"] += 1
                    if (
                        "values" not in p["trials"][-1]
                        or p["chosen"] != p["choices"][0]
                    ):
                        continue
                    c["one_keep"] += 1
                    if "extended" in p:
                        c["reviewed"] += 1
                        continue
                    if len(p["trials"]) >= 4:
                        continue
                    v = ok[0]["values"]
                    check(len(v) == len(p["choices"]) >= 2, "wrong score count")
                    gap = max(v[1:]) - v[0]
                    if -0.01 <= gap < p.get("margin", cfg["cfg"]["margin"]) / 2:
                        c["weak"] += 1
                        c["equal_scores"] += int(min(v) == max(v))
                        c["all_terminal"] += int(all(ok[0]["terminal"]))
                screen.update(c)
                by_game[k] = dict(c)
        check(
            stats == Counter(evidence["outcomes"]) == Counter(result["outcomes"]),
            "outcome count",
        )
    rng = np.random.default_rng(97001)
    selected = rng.integers(0, 48, (10000, 48))
    base = runs[CONTROL]
    results = {}
    for name, rows in runs.items():
        diff = np.array([rows[k][0] - base[k][0] for k in order])
        paired = diff.reshape(48, 2).sum(1)
        samples = paired[selected].sum(1) / 96
        results[name] = dict(
            wins=sum(v[0] for v in rows.values()),
            changed=sum(rows[k][1] != base[k][1] for k in order),
            gained=int((diff > 0).sum()),
            lost=int((diff < 0).sum()),
            mean=float(diff.mean()),
            ci95=np.percentile(samples, [2.5, 97.5]).tolist(),
            new_wins=sorted(k for k in residual if rows[k][0]),
        )
    return dict(
        program=sha(Path(__file__)),
        inputs=files,
        comparisons=results,
        unresolved=len(residual),
        still_unresolved=sorted(
            k for k in residual if not any(d[k][0] for d in runs.values())
        ),
        screen=dict(screen),
        weak_games=sum(c.get("weak", 0) > 0 for c in by_game.values()),
        weak_residual=sum(by_game[k].get("weak", 0) > 0 for k in residual),
        by_game=by_game,
    )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    p = a / "order-audit-97.json"
    r = audit(a)
    if p.exists():
        check(r == read(p), "changed analysis")
    else:
        with p.open("x") as f:
            json.dump(r, f, indent=2)
    print(r["comparisons"])
    print(r["screen"], r["weak_games"], r["weak_residual"], len(r["still_unresolved"]))
