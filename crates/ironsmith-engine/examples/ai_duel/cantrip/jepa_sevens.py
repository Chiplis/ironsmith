"""Recover first sevens and the resulting v115 hands on training lists only."""

from pathlib import Path
from collections import Counter
import json, sys, subprocess, resource
from jepa_boundaries import schedule
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest, save

HERE = Path(__file__).resolve().parent
PROGRAM = "actor-opening-training"
LIMIT = 304


def requests(jobs, bulk):
    check(len(jobs) == len(bulk) == 792, "unexpected training plan")
    out = []
    for k in range(LIMIT):
        x, y, z = jobs[k], jobs[k + 396], bulk[k]
        check(
            x["pair"] == z["pair"] == y["pair"][::-1]
            and x["fold"] == y["fold"] == z["fold"]
            and x["format"] == y["format"] == z["format"]
            and z["seeds"] == [v + 1000000 for v in x["seeds"]],
            "misaligned rotations",
        )
        out.extend([dict(x, seeds=x["seeds"] + z["seeds"]), y])
    seen = {tuple(sorted(v["pair"])) for v in out}
    check(
        len(seen) == LIMIT
        and len({s for v in out for s in v["seeds"]}) == LIMIT * 12
        and not seen.intersection(tuple(sorted(j["pair"])) for j in jobs[LIMIT:396]),
        "reserved matchup",
    )
    return out


def validate(data, job, lists):
    check(
        set(data) == {"games", "pair"} and data["pair"] == job["pair"], "wrong matchup"
    )
    for r, seed in zip(data["games"], job["seeds"], strict=True):
        check(
            set(r) == {"seed", "seats"} and r["seed"] == seed and len(r["seats"]) == 2,
            "wrong game",
        )
        for seat, obs in enumerate(r["seats"]):
            d = lists[job["pair"][seat ^ (seed & 1)]]
            check(
                d["split"] == "train"
                and d["format"] == job["format"]
                and set(obs) == {"initial", "kept"},
                "wrong list",
            )
            info, kept = obs["initial"], obs["kept"]
            check(
                set(info) == {"actor", "hand", "redraw"}
                and info["actor"] == seat
                and type(info["redraw"]) == bool,
                "unexpected hand fields",
            )
            first = info["hand"]
            check(
                len(first) == 7
                and 5 <= len(kept) <= 7
                and info["redraw"] == (len(kept) < 7)
                and (info["redraw"] or first == kept),
                "invalid mulligan",
            )
            for hand in (first, kept):
                check(
                    hand == sorted(hand) and Counter(hand) <= Counter(d["main"]),
                    "incorrect card count",
                )


def run(a, only):
    out = a / "sevens"
    cfg = load(a / "boundaries/settings.json")
    bulk = load(a / "bulk-data-1/settings.json")
    check(
        cfg["jobs"] == schedule(4)
        and cfg["files"] == bulk["files"]
        and bulk["batch"] == 1
        and all(digest(p) == h for p, h in cfg["files"].items()),
        "wrong frozen data",
    )
    jobs = requests(cfg["jobs"], bulk["plan"])
    decks = load(Path("train.json"))["decks"]
    check(only or (out / "settings.json").exists(), "register first")
    manifest(
        out,
        dict(
            mode="opening-training",
            actor=digest(a / PROGRAM),
            boundary=digest(a / "boundaries/settings.json"),
            bulk=digest(a / "bulk-data-1/settings.json"),
            files=cfg["files"],
            jobs=jobs,
            source={
                k: digest(HERE / k)
                for k in (
                    "opening_training.rs",
                    "cantrip_lab.rs",
                    "jepa_sevens.py",
                    "test_jepa_sevens.py",
                    "jepa_boundaries.py",
                )
            },
            scope="Training games only. First 304 unordered matchups in both seat orders from boundaries and first 38 bulk shards. Exclude each remaining matchup in both orders. Reconstruct both London hands with native v115. No game outcomes in this archive.",
        ),
    )
    if only:
        return
    sig = digest(out / "settings.json")
    records = {}
    counts = Counter()
    with subprocess.Popen(
        [a / PROGRAM, "opening-training"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as native:
        for i, job in enumerate(jobs):
            p = out / f"{i:03}.json.gz"
            if not p.exists():
                print(
                    json.dumps([job["pair"], job["seeds"]]),
                    file=native.stdin,
                    flush=True,
                )
                raw = native.stdout.readline()
                check(bool(raw), "missing native response")
                row = json.loads(raw)
                validate(row, job, decks)
                save(p, dict(plan=sig, record=row))
            item = load(p)
            check(item["plan"] == sig, "stale data")
            validate(item["record"], job, decks)
            records[p.name] = digest(p)
            counts.update(
                len(s["kept"]) for r in item["record"]["games"] for s in r["seats"]
            )
            if i < 3 or (i + 1) % 20 == 0:
                print(i + 1, len(jobs), sum(counts.values()), flush=True)
        native.stdin.close()
        check(
            not native.stdout.read() and native.wait() == 0,
            "unexpected response or failure",
        )
    check(sum(counts.values()) == 7296, "missing hands")
    cpu = resource.getrusage(resource.RUSAGE_CHILDREN)
    report = dict(
        plan=sig,
        files=records,
        counts=counts,
        games=sum(counts.values()) // 2,
        child_cpu_this_run=cpu.ru_utime + cpu.ru_stime,
    )
    if (out / "result.json").exists():
        r = load(out / "result.json")
        for k in ("plan", "files", "games"):
            check(r[k] == report[k], "different result")
    else:
        f = out / "result.tmp"
        f.write_text(json.dumps(report, indent=2) + "\n")
        f.replace(out / "result.json")
    print(counts, flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
