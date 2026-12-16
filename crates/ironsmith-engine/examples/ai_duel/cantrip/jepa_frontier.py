"""Offline coverage of the frozen development panel. No live or training inputs."""

from pathlib import Path
import csv, gzip, hashlib, json, sys

# Locked before the position-only comparison finished. Include repeated controls.
PLAYERS = """
resources resources-segments medium-base imminent-base timing-base timing
timing-control beam-base beam timing-reviewed outlook follow
intent-dev follow-segments durable imminent develop recovery
segmented route settle dual lines pressure
jepa-only evidence tactics endings impact-dev priority
consensus patience belief supported initiative scalar
medium-bulk-dev impact-control round-control counterplay tournament distribution-full
cascade trajectory relay interrupt strategy reply
table-control sequence table tempo1 reserve turn1
round-jepa distribution london""".split()
CONTROL = "resources-segments"


def check(ok, why):
    if not ok:
        raise ValueError(why)


def load(p):
    with gzip.open(p) if p.suffix == ".gz" else p.open("rb") as f:
        return json.load(f)


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def table(p):
    with p.open(newline="") as stream:
        return list(csv.DictReader(stream))


def summarize(rows, players):
    rest = [r for r in rows if CONTROL not in r["wins"]]
    missed = [r for r in rest if not set(players).intersection(r["wins"])]
    return dict(
        players=len(players),
        games=len(rows),
        control_nonwins=len(rest),
        recovered=len(rest) - len(missed),
        unresolved=len(missed),
        deals=len({r["deal"] for r in missed}),
        control_unchanged=sum(r["changes"] == 0 for r in missed),
        teacher_losses=sum(r["teacher_loss"] for r in missed),
        prefixes=sum(r["prefixes"] for r in missed),
        prefix_wins=sum(r["prefix_wins"] for r in missed),
        prefix_errors=sum(r["prefix_errors"] for r in missed),
        singles=sum(r["singles"] for r in missed),
        single_errors=sum(r["single_errors"] for r in missed),
        single_wins=sum(r["single_wins"] for r in missed),
        single_rescues=[[r["deal"], r["seat"]] for r in missed if r["single_wins"]],
        redraw_errors=sum(r["redraw_error"] for r in missed),
        redraw_rescues=[[r["deal"], r["seat"]] for r in missed if r["redraw_win"]],
    )


def run(a):
    p = a / "dev/settings.json"
    plan = load(p)
    check(
        plan["split"] == "development"
        and len(plan["games"]) == 48
        and len(set(PLAYERS)) == len(PLAYERS) == 57,
        "wrong panel",
    )
    check(
        all(
            g["file"] == "train.json" and g["seed"] == 140000000 + 101 * i
            for i, g in enumerate(plan["games"])
        ),
        "wrong assignments",
    )
    schedule = digest(p)
    out = a / "frontier"
    out.mkdir(exist_ok=True)
    checks = [
        "dev/settings.json",
        "forks/settings.json",
        "forks/changes.csv",
        "reach/settings.json",
        "reach/effects.csv",
        "redraw-effects/settings.json",
    ]
    effects = table(a / "reach/effects.csv")
    forks = table(a / "forks/changes.csv")
    check(
        load(a / "reach/settings.json")["deals"]
        == load(a / "redraw-effects/settings.json")["source"]["schedule"]
        == schedule,
        "different trials",
    )
    check(
        len({r["prefix"] for r in forks}) == len(forks) == 1515
        and len({(r["game"], r["trial"]) for r in effects}) == len(effects) == 725,
        "incomplete",
    )
    for key in PLAYERS:
        check(
            load(a / key / "settings.json")["schedule"] == schedule
            and load(a / key / "result.json")["games"] == 96,
            "bad arm " + key,
        )
        checks.extend([key + "/settings.json", key + "/result.json"])
    result = []
    for i, g in enumerate(plan["games"]):
        ref = load(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "wrong reference")
        for s in (0, 1):
            f = f"{i:03}-{s}.json.gz"
            wins = ["v115"] if ref["end"].get("winner") == s else []
            errors = []
            for key in PLAYERS:
                d = load(a / key / f)
                check(
                    d["seed"] == g["seed"]
                    and d["seat"] == s
                    and d.get("matchup", g) == g,
                    "wrong game " + key,
                )
                if d["end"].get("winner") == s:
                    wins.append(key)
                if "error" in d["end"]:
                    errors.append(key)
                if key == CONTROL:
                    changes = len(d["changes"])
            alt = load(a / "redraw-effects" / f)
            check(
                alt["game"] == g
                and alt["seat"] == s
                and alt["teacher"].get("winner") == ref["end"].get("winner"),
                "redraw",
            )
            e = [r for r in effects if int(r["game"]) == i and int(r["seat"]) == s]
            paths = [
                r for r in forks if int(r["seed"]) == g["seed"] and int(r["seat"]) == s
            ]
            result.append(
                dict(
                    deal=i,
                    seat=s,
                    format=g["format"],
                    wins=wins,
                    errors=errors,
                    changes=changes,
                    teacher_loss=ref["end"].get("winner") == 1 - s,
                    redraw_win=alt["other"].get("winner") == s,
                    redraw_error="error" in alt["other"],
                    singles=len(e),
                    single_wins=sum(int(r["won"]) for r in e),
                    single_errors=sum(bool(r["error"]) for r in e),
                    prefixes=len(paths),
                    prefix_wins=sum(r["winner_after"] == str(s) for r in paths),
                    prefix_errors=sum(bool(r["error"]) for r in paths),
                )
            )
    check(
        sum(r["prefixes"] for r in result) == len(forks)
        and sum(r["singles"] for r in result) == len(effects),
        "unmatched rows",
    )
    for key in PLAYERS:
        check(
            sum(key in r["wins"] for r in result)
            == load(a / key / "result.json")["outcomes"]["wins"],
            "wrong score " + key,
        )
    sources = ["v115", *PLAYERS]
    report = summarize(result, sources)
    reduced = summarize(
        result, [k for k in sources if k not in {"timing", "timing-control"}]
    )
    spec = dict(
        program=digest(Path(__file__)),
        inputs={f: digest(a / f) for f in checks},
        players=sources,
        base=CONTROL,
    )
    cfg = out / "settings.json"
    if cfg.exists():
        check(load(cfg) == spec, "locked")
    else:
        cfg.write_text(json.dumps(spec, indent=2) + "\n")
    record = dict(summary=report, without_timing=reduced, rows=result)
    dest = out / "result.json"
    if dest.exists():
        check(load(dest) == record, "changed result")
    else:
        dest.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(report))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
