"""Independent short paired reproductions at four Phyrexian mana prompts."""

from pathlib import Path
import sys, json
from jepa_features import digest
from jepa_worlds import check_root, read, Host, MODE, manifest, fingerprint
from jepa_frontier import check, load
from jepa_wide_duels import cpu
from jepa_trick_coverage import visible


def verify(a):
    source = load(a / "cost-choices/cases/settings.json")
    plan = load(a / "cost-replay/settings.json")
    check(
        plan["cases"] == digest(a / "cost-choices/cases/settings.json")
        and source["plan"]
        == plan["source"]
        == digest(a / "cost-choices/settings.json"),
        "other plan",
    )
    base = load(a / "cost-choices/settings.json")
    check(
        all(digest(k) == h for k, h in base["native"].items()),
        "different native baseline",
    )
    cases = source["selected"]
    check(len(cases) == 44, "incomplete schedule")
    names = [""] + load(Path("names.json"))
    order = sorted({c["card"] for c in cases})
    chosen = {
        names[k]: min(
            (i for i, c in enumerate(cases) if c["card"] == k),
            key=lambda i: (cases[i]["index"], i),
        )
        for k in order
    }
    out = a / "cost-short"
    manifest(
        out,
        dict(
            plan=digest(a / "cost-replay/settings.json"),
            code=digest(__file__),
            chosen=chosen,
            rule="Minimum prefix length per named spell in the 44-case schedule, ties by fixed schedule order. No outcome comparison. Recheck the archived option and change only that choice in a new process.",
        ),
    )
    return out, cases, chosen, base


def end(row, c, life):
    d = visible(row)
    s = c["seat"]
    return dict(
        copies=d["hand"][c["card"]],
        phase=d["phase"],
        on_stack=d["stack"][c["card"]],
        life=row["life"][s],
        delta=row["life"][s] - life,
        fingerprint=fingerprint(row),
    )


def stop(c, g, choice):
    h = Host("train.json", c["pair"], "115", MODE)
    seat = c["seat"]
    try:
        r = h.ask("start", c["seed"], 2)
        for j in range(c["index"] + 1):
            check_root(g["rows"][j], r)
            if j == c["index"] - 1:
                before = r["life"][seat]
                check(
                    fingerprint(r) == c["cast"]
                    and visible(r)["hand"][c["card"]] == c["copies"],
                    "other cast",
                )
            if j == c["index"]:
                check(
                    r["actor"] == seat
                    and fingerprint(r) == c["mode"]
                    and r["ask"] == "ChooseModes"
                    and bytes.fromhex(r["x"])[4] == 2
                    and r["base"] == c["base"],
                    "other choice",
                )
                break
            r = h.ask("play" if j else "finish", r["base"])
        r = h.ask("play", choice)
        after = []
        for j in range(c["index"] + 1, 1801):
            if "error" in r:
                raise ValueError(r["error"])
            if "x" not in r or r["turn"] != c["turn"]:
                return dict(before=before, own=after, next=None)
            if choice == c["base"]:
                check_root(g["rows"][j], r)
            if r["actor"] == seat:
                if r["ask"] == "Priority":
                    return dict(before=before, own=after, next=end(r, c, before))
                after.append(dict(ask=r["ask"], base=r["base"], life=r["life"][seat]))
            r = h.ask("play", r["base"])
        raise ValueError("too many prompts")
    finally:
        h.close()


def run(a):
    out, cases, chosen, base = verify(a)
    records = {}
    start = cpu()
    for name, i in chosen.items():
        c = cases[i]
        key = f"card-games-0/{c['job']:04}.json.gz"
        check(digest(a / key) == base["source"][key], "different teacher")
        g = read(a / key)[c["position"]]
        check((g["seed"], g["pair"]) == (c["seed"], c["pair"]), "wrong matchup")
        x, y = [stop(c, g, v) for v in (c["base"], c["alt"])]
        check(x["before"] == y["before"], "wrong life")
        records[name] = dict(
            index=i, before_copies=c["copies"], original=x, alternate=y
        )
        print(
            name,
            i,
            c["copies"],
            x["before"],
            [
                (
                    r["next"] and (r["next"]["copies"], r["next"]["delta"]),
                    [w["ask"] for w in r["own"]],
                )
                for r in (x, y)
            ],
            flush=True,
        )
    data = dict(plan=digest(out / "settings.json"), records=records)
    report = out / "result.json"
    if report.exists():
        check(load(report) == data, "replay changed")
    else:
        report.write_text(json.dumps(data, indent=2) + "\n")
    print("cpu", cpu() - start, flush=True)
    crosscheck(a)


def crosscheck(a):
    out, cases, chosen, base = verify(a)
    report = load(out / "result.json")
    check(report["plan"] == digest(out / "settings.json"), "changed proof")
    found = 0
    for k, i in chosen.items():
        file = a / f"cost-replay/{i:03}.json.gz"
        if not file.exists():
            continue
        r = read(file)
        check(
            r["plan"] == digest(a / "cost-replay/settings.json")
            and r["case"] == cases[i],
            "other experiment",
        )
        for key in ("original", "alternate"):
            u = report["records"][k][key]
            v = r[key]
            check(
                u["before"] == v["before"]
                and (u["next"] is None) == (v["next"] is None)
                and (
                    not u["next"]
                    or all(v["next"][q] == value for q, value in u["next"].items())
                ),
                "changed next prompt",
            )
        found += 1
    print("full matches", found)
    if (a / "cost-replay/result.json").exists():
        check(found == 4, "missing cases")


if __name__ == "__main__":
    (crosscheck if "--check" in sys.argv else run)(Path(sys.argv[1]))
