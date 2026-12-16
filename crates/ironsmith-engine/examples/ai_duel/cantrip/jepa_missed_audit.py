"""Check the development-only missed-move archive and count distinct opportunities.

Run in the frozen actor's directory with the campaign root as the argument.
No estimated live win rate follows from picking a move with the benefit of hindsight.
"""

import sys
import gzip
import json
import hashlib
from collections import Counter
from pathlib import Path


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def load(p):
    with gzip.open(p, "rb") if p.suffix == ".gz" else p.open("rb") as f:
        return json.load(f)


def check(ok, why):
    if not ok:
        raise ValueError(str(why))


def outcome(end, seat):
    if "error" in end or "winner" not in end:
        return "missing"
    if end["winner"] is None:
        return "draw"
    check(end["winner"] in (0, 1), "bad winner")
    return "won" if end["winner"] == seat else "lost"


def group(rows):
    def count(kind):
        selected = [r for r in rows if r["result"] == kind]
        return dict(
            deals=len({r["deal"] for r in selected}),
            games=len({(r["deal"], r["seat"]) for r in selected}),
            decisions=len({(r["deal"], r["seat"], r["index"]) for r in selected}),
            by_prompt=dict(Counter(r["ask"] for r in selected)),
        )

    return dict(
        decisions=len({(r["deal"], r["seat"], r["index"]) for r in rows}),
        alternatives=len(rows),
        outcomes=dict(Counter(r["result"] for r in rows)),
        rescue=count("rescue"),
        harm=count("harm"),
    )


def run(a):
    src = a / "resources-segments"
    out = a / "missed-resources"
    cfg = load(out / "settings.json")
    for k, p in [
        ("development", a / "dev/settings.json"),
        ("settings", src / "settings.json"),
        ("actor", "actor"),
        ("model", "v115.json"),
        ("names", "names.json"),
        ("decks", "train.json"),
        ("program", a / "v57/jepa_missed.py"),
    ]:
        check(cfg[k] == sha(p), p)
    check(
        load(src / "settings.json")["schedule"] == cfg["development"], "wrong schedule"
    )
    jobs = load(a / "dev/settings.json")["games"]
    check(len(jobs) == 48 and len(cfg["inputs"]) == 96, "wrong development size")
    paths = {}
    expected = []
    kinds = {}
    final = {}
    controls = {}
    attempts = 0
    for n, h in enumerate(cfg["inputs"]):
        deal, seat = divmod(n, 2)
        path = src / f"{deal:03}-{seat}.json.gz"
        check(sha(path) == h, path)
        d = load(path)
        check(
            d["matchup"] == jobs[deal]
            and d["seed"] == jobs[deal]["seed"]
            and d["seat"] == seat,
            path,
        )
        final[deal, seat] = outcome(d["end"], seat)
        for p in d["probes"]:
            attempts += 1
            trials = p["trials"]
            if not trials or any("error" not in t for t in trials):
                continue
            i = p["index"]
            key = (deal, seat, i)
            moves = p["choices"]
            check(
                key not in kinds
                and moves[0] == p["chosen"]
                and len(moves) == len(set(moves)) == len(p["names"])
                and len(moves) >= 2,
                key,
            )
            failures = sorted({t["error"] for t in trials})
            kinds[key] = failures[0] if len(failures) == 1 else "multiple causes"
            for j, move in enumerate(moves):
                f = out / f"{deal:03}-{seat}-{i}-{move}.json.gz"
                r = load(f)
                check(
                    r["key"] == [*key, move, p["observation"]] and f.name not in paths,
                    f,
                )
                paths[f.name] = sha(f)
                result = outcome(r["end"], seat)
                if not j:
                    controls[key] = result
                    continue
                base = controls[key]
                check("draw" not in (base, result), "draw needs separate accounting")
                category = (
                    "unavailable"
                    if "missing" in (base, result)
                    else {
                        ("won", "won"): "kept",
                        ("won", "lost"): "harm",
                        ("lost", "lost"): "unchanged",
                        ("lost", "won"): "rescue",
                    }[base, result]
                )
                expected.append(
                    dict(
                        deal=deal,
                        seat=seat,
                        index=i,
                        ask=p["ask"],
                        turn=p["turn"],
                        errors=failures,
                        teacher=p["names"][0],
                        alternative=p["names"][j],
                        move=move,
                        result=category,
                    )
                )
    check(set(paths) == {f.name for f in out.glob("*.json.gz")}, "extra files")

    def ident(r):
        return (r["deal"], r["seat"], r["index"], r["move"])

    check(
        sorted(expected, key=ident) == sorted(load(out / "effects.json"), key=ident),
        "different effects",
    )
    check(group(expected) == load(out / "result.json"), "different results")
    check(attempts == load(src / "result.json")["probes"], "different attempt count")
    actual_losses = [r for r in expected if final[ident(r)[:2]] == "lost"]
    with_miss = {k[:2] for k in kinds if final[k[:2]] == "lost"}
    by_reason = {
        name: group([r for r in actual_losses if kinds[ident(r)[:3]] == name])
        for name in sorted(set(kinds.values()))
    }
    summary = dict(
        program=sha(__file__),
        source=sha(out / "result.json"),
        effects=sha(out / "effects.json"),
        plan=sha(out / "settings.json"),
        searches=attempts,
        failed=len(kinds),
        files=len(paths),
        original_games=dict(Counter(final.values())),
        reasons=dict(Counter(kinds.values())),
        teacher_continuations=dict(Counter(controls.values())),
        teacher_vs_archived=dict(
            Counter(b + " then " + final[k[:2]] for k, b in controls.items())
        ),
        lost_games_with_failed_search=len(with_miss),
        originally_lost=group(actual_losses),
        originally_lost_by_reason=by_reason,
        replay_files=paths,
    )
    dest = out / "audit.tmp"
    dest.write_text(json.dumps(summary, sort_keys=True, indent=2) + "\n")
    dest.replace(out / "audit.json")
    del summary["replay_files"]
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
