"""Screen the same-turn search on every other teacher deal, retaining both seats."""

from pathlib import Path
import sys, json
from collections import Counter
import numpy as np
from jepa_campaign import settings
from jepa_frontier import check, load, digest
from jepa_finish import menu, propose, follow
from jepa_worlds import read, save, manifest, Host, MODE, fingerprint
from jepa_match import Watch, partial, play
from jepa_report import interval
from jepa_wide_duels import cpu


class FinishOnce:
    def __init__(self):
        self.probes = []
        self.cost = Counter()
        self.selected = False
        self.pending = None

    def done(self):
        return self.selected and self.pending is None

    def decide(self, host, row, prev, index):
        if self.pending is not None:
            p, self.pending = self.pending, None
            other = follow(p, row) if p["index"] + 1 == index else None
            return row["base"] if other is None else other
        if self.selected:
            return row["base"]
        proposal = propose(host, row)
        if proposal is None:
            return row["base"]
        proposal["index"] = index
        self.probes.append(proposal)
        self.cost["draws"] += len(proposal["trials"])
        if not proposal["pick"]:
            return row["base"]
        self.selected = True
        if proposal["pick"]["second"]:
            self.pending = proposal
        return proposal["pick"]["first"]


def eligible(ref, seat):
    # If no prompt could trigger the planner then the teacher trajectory is exact.
    return [i for i, r in enumerate(ref["rows"]) if r["actor"] == seat and menu(r)]


def audit(game, ref, seat, indices):
    check(
        game["seat"] == seat and game["seed"] == ref["game"]["seed"],
        "changed assignment",
    )
    chosen = None
    for probe in game["probes"]:
        i = probe["index"]
        row = ref["rows"][i]
        check(
            i in indices
            and probe["choices"] == menu(row)
            and fingerprint(row) == probe["observation"]
            and row["actor"] == seat
            and chosen is None,
            "wrong prompt",
        )
        successes = [v for v in probe["trials"] if "wins" in v]
        check(len(probe["trials"]) <= 4 and len(successes) <= 2, "bad sample count")
        if probe["pick"]:
            chosen = probe
            key = [probe["pick"]["first"], probe["pick"]["second"]]
            check(
                len(successes) == 2 and all(key in t["wins"] for t in successes),
                "unsupported win",
            )
    reached = [p["index"] for p in game["probes"]]
    check(reached == (indices[: len(reached)] if chosen else indices), "omitted search")
    if not chosen:
        check(not game["changes"], "unplanned change")
    else:
        p = chosen["pick"]
        root = chosen["index"]
        expected = []
        if p["first"] != chosen["choices"][0]:
            expected.append((root, chosen["observation"], p["first"]))
        if p["second"]:
            obs, ask, base, move = p["second"]
            if game["changes"] and game["changes"][-1]["index"] == root + 1:
                check(
                    (game["changes"][-1]["ask"], game["changes"][-1]["base"])
                    == (ask, base),
                    "wrong second choice",
                )
                expected.append((root + 1, obs, move))
        check(
            [(m["index"], m["observation"], m["choice"]) for m in game["changes"]]
            == expected,
            "unplanned deviation",
        )
    if not game["changes"]:
        check(
            all(
                game["end"].get(k) == ref["end"].get(k)
                for k in ("winner", "turn", "life", "error")
            ),
            "different unchanged result",
        )
    return chosen


def process(a, g, i, s, folder, settings_sha):
    ref = read(a / "dev" / f"{i:03}.json.gz")
    check(g == ref["game"] and i != 25, "bad or discovery deal")
    dest = folder / f"{i:03}-{s}.json.gz"
    ids = eligible(ref, s)
    if not dest.exists():
        start = cpu()
        if not ids or "winner" not in ref["end"]:
            game = dict(
                seed=g["seed"],
                seat=s,
                end=ref["end"],
                probes=[],
                changes=[],
                prompts=len(ref["rows"]),
            )
        else:
            host = Host(g["file"], g["pair"], "115", MODE, actor=a / "actor-extend")
            try:
                game = play(Watch(host, segments=True), g["seed"], s, FinishOnce(), ref)
            finally:
                host.close()
        game["seconds_cpu"] = cpu() - start
        if game["changes"]:
            game["replay"] = partial(g, game, len(game["changes"]))
        save(dest, dict(plan=settings_sha, **game))
    d = read(dest)
    check(d["plan"] == settings_sha, "wrong policy")
    proposal = audit(d, ref, s, ids if "winner" in ref["end"] else [])
    if d["changes"]:
        check(
            all(
                d["end"].get(k) == d["replay"].get(k)
                for k in ("winner", "turn", "life", "error")
            ),
            "failed replay",
        )
    after = int(d["end"].get("winner") == s)
    before = int(ref["end"].get("winner") == s)
    return dict(
        deal=i,
        seat=s,
        sha=digest(dest),
        file=dest.name,
        probes=len(d["probes"]),
        eligible=len(ids),
        proposed=bool(proposal),
        changes=len(d["changes"]),
        planned_second=bool(proposal and proposal["pick"]["second"]),
        seconds_cpu=d["seconds_cpu"],
        before=before,
        after=after,
        effect=after - before,
        error=d["end"].get("error"),
    )


def run(a, register_only):
    panel = settings("development")
    check(panel == load(a / "dev/settings.json"), "wrong panel")
    folder = a / "finish-other"
    if not register_only:
        check((folder / "settings.json").exists(), "register first")
    files = [
        "jepa_finish_panel.py",
        "jepa_wide_duels.py",
        "jepa_finish.py",
        "jepa_match.py",
        "jepa_turn.py",
        "jepa_distance.py",
        "cantrip_lab.rs",
    ]
    manifest(
        folder,
        dict(
            source={k: digest(Path(__file__).with_name(k)) for k in files},
            schedule=digest(a / "dev/settings.json"),
            actor=digest(a / "actor-extend"),
            teacher=digest(Path("actor")),
            exclude=[25],
            primary="Net change versus teacher over the other 47 development deals, both seats. Exclude discovered example. No eligible prompt means unchanged v115. Keep teacher errors as non-wins. One plan at most, then v115. Replay all changed games.",
        ),
    )
    if register_only:
        return
    assignments = digest(folder / "settings.json")
    rows = []
    for i, g in enumerate(panel["games"]):
        if i == 25:
            continue
        for s in (0, 1):
            r = process(a, g, i, s, folder, assignments)
            rows.append(r)
            print(
                len(rows),
                i,
                s,
                r["probes"],
                r["changes"],
                r["effect"],
                round(r["seconds_cpu"], 2),
                flush=True,
            )
    check(len(rows) == 94, "incomplete")
    diff = np.array([r["effect"] for r in rows])
    report = dict(
        settings=assignments,
        games=len(rows),
        deals=47,
        probes=sum(r["probes"] for r in rows),
        proposed=sum(r["proposed"] for r in rows),
        changed=sum(bool(r["changes"]) for r in rows),
        wins=sum(r["after"] for r in rows),
        rescued=int((diff == 1).sum()),
        lost=int((diff == -1).sum()),
        errors=sum(bool(r["error"]) for r in rows),
        estimate=interval(diff.reshape(-1, 2).mean(1)),
        rows=rows,
    )
    (folder / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (folder / "result.tmp").replace(folder / "result.json")
    print({k: v for k, v in report.items() if k != "rows"})


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
