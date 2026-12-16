"""Diagnostic hidden-card rechecks of consecutive outcome-changing development choices."""

from collections import Counter
from pathlib import Path
import json, random, sys, time
from jepa_campaign import settings
from jepa_frontier import load, check, digest
from jepa_match import Watch
from jepa_compound import schedule, verify
from jepa_worlds import Host, MODE, read, save, manifest, fingerprint

ATTEMPTS = 12
WINDOW = 1


def classify(before, after, seat):
    if "winner" not in before or "winner" not in after:
        return "unfinished"
    if before["winner"] == seat:
        return "kept" if after["winner"] == seat else "harm"
    return "rescue" if after["winner"] == seat else "unchanged"


def eligible(c, second):
    return (
        second
        and second["index"] == c["index"] + 1
        and second["turn"] == c["turn"]
        and second["ask"]
        in ("May", "ChooseModes", "ChooseTarget", "DeclareAttackers", "DeclareBlockers")
    )


def probe(w, c, second, pick):
    # One observation-based stream, including failed samples. Never retain a real hidden hand.
    rng = random.Random("two-action-check-1:" + c["observation"])
    results = []
    for _ in range(ATTEMPTS):
        salt = rng.getrandbits(56)
        arms = w.ask("lines", salt, [c["base"], c["move"]], WINDOW, {}, 8, False)
        trial = dict(salt=salt)
        results.append(trial)
        if isinstance(arms, dict):
            trial["error"] = arms["error"]
            continue
        check(len(arms) == 2 and len(arms[0]["states"]) == 1, "different root count")
        alt = arms[1]
        row = alt["next"]
        if (
            not row
            or fingerprint(row) != second["observation"]
            or pick not in alt["picks"]
        ):
            trial["error"] = "unavailable follow-up"
            continue
        verify(row, second, c["seat"], pick)
        seq = [
            arms[0]["states"][0],
            alt["states"][0],
            alt["states"][1 + alt["picks"].index(pick)],
        ]
        check(not any("truth" in s for s in seq), "privileged output")
        trial["states"] = [
            {k: s[k] for k in ("winner", "turn", "life") if k in s} for s in seq
        ]
    return results


def run(a, follow):
    panel = settings("development")
    check(panel == load(a / "dev/settings.json"), "wrong panel")
    source = a / "compound"
    jobs = schedule(load(a / "distance/result.json")["rows"])
    actor = a / "actor-extend"
    out = a / "compound-check"
    manifest(
        out,
        dict(
            program=digest(Path(__file__)),
            actor=digest(actor),
            source=digest(source / "settings.json"),
            assignments=digest(a / "distance/result.json"),
            attempts=ATTEMPTS,
            window=WINDOW,
            rule="All changed win credits with an adjacent eligible move on the same turn. Count only paired outright results through the end of the next turn. Failed samples and unfinished continuations are separate.",
        ),
    )
    records = []
    for i, j, _, sha in jobs:
        f = f"{i:03}-{j:02}.json.gz"
        if follow:
            while not (source / f).exists():
                time.sleep(20)
        if not (source / f).exists():
            return
        r = read(source / f)
        original = read(a / "reach" / f)
        g = panel["games"][i]
        check(
            r["source"] == sha == digest(a / "reach" / f) and original["game"] == g,
            "changed input",
        )
        c = original["action"]
        seat = c["seat"]
        second = r["second"]
        if not eligible(c, second):
            continue
        choices = {
            second["picks"][k]
            for k, v in r["ends"].items()
            if classify(original["end"], v, seat) in ("rescue", "harm")
        }
        for pick in sorted(choices):
            record = out / f"{i:03}-{j:02}-{pick}.json.gz"
            if not record.exists():
                h = Host(g["file"], g["pair"], "115", MODE, actor=actor)
                try:
                    w = Watch(h, segments=True)
                    row = w.ask("start", g["seed"], 2)
                    for _ in range(c["index"]):
                        row = w.ask("play", row["base"])
                    verify(row, c, seat, c["move"])
                    trials = probe(w, c, second, pick)
                    save(record, dict(trials=trials, source=digest(source / f)))
                finally:
                    h.close()
            d = read(record)
            check(
                len(d["trials"]) == ATTEMPTS and d["source"] == digest(source / f),
                "wrong recheck",
            )
            ok = [t["states"] for t in d["trials"] if "states" in t]

            def summary(n):
                return dict(Counter(classify(s[n], s[2], seat) for s in ok))

            records.append(
                dict(
                    deal=i,
                    seat=seat,
                    trial=j,
                    pick=pick,
                    errors=dict(
                        Counter(t["error"] for t in d["trials"] if "error" in t)
                    ),
                    teacher=summary(0),
                    first_only=summary(1),
                    file=record.name,
                    sha=digest(record),
                )
            )
            print(records[-1], flush=True)
    if follow:
        while not (source / "result.json").exists():
            time.sleep(20)
    if (source / "result.json").exists():
        (out / "result.json").write_text(
            json.dumps(
                dict(rows=records, input=digest(source / "result.json")), indent=2
            )
            + "\n"
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv)
