"""Compare public action voting rules on six frozen search policies with the same engine."""

from collections import Counter
from pathlib import Path
import sys
from jepa_frontier import check, digest, load
from jepa_first_choice import compare
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
BASE = "resources-segments"
VERSIONS = {
    BASE: 39,
    "outlook": 39,
    "follow-segments": 20,
    "segmented": 19,
    "initiative": 34,
    "route": 29,
}
FAMILY = {
    BASE: "resources",
    "outlook": "resources",
    "follow-segments": "follow",
    "segmented": "tempo",
    "initiative": "initiative",
    "route": "route",
}
RULES = ("supplement", "plurality", "explore", "corroborate")


def choose(rule, base, picks):
    """Break ties by the first active expert. Resources and outlook share a controller."""
    check(rule in RULES and picks and set(picks) <= set(VERSIONS), "unknown experts")
    check(all(type(k) is int and k >= 0 for k in [base, *picks.values()]), "bad action")
    leader = next(iter(picks.values()))
    if rule == "plurality":
        n = Counter(picks.values())
        return max(picks.values(), key=n.get)
    supporters = {k: set() for k in picks.values() if k != base}
    if not supporters:
        return base
    for name, action in picks.items():
        if action != base:
            supporters[action].add(FAMILY[name])
    best = max(supporters, key=lambda k: len(supporters[k]))
    if rule == "corroborate":
        if len(supporters[best]) >= 2:
            return best
        return base if base in picks.values() else leader
    if leader != base:
        return leader
    return best if rule == "explore" or len(supporters[best]) >= 2 else base


class Committee:
    """Only experts that chose the played action may vote at the next decision."""

    def __init__(self, rule):
        check(rule in RULES, "bad vote mode")
        self.active = tuple(VERSIONS)
        self.rule = rule
        self.log = []

    def step(self, index, base, votes):
        check(set(self.active) == set(votes), "missing or reinstated participant")
        ordered = {k: votes[k] for k in self.active}
        action = choose(self.rule, base, ordered)
        live = tuple(k for k, v in ordered.items() if v == action)
        check(bool(live), "no supporting trajectory")
        if live != self.active:
            self.log.append(dict(index=index, base=base, picks=ordered, chosen=action))
        self.active = live
        return action


def replay(rule, actions):
    check(set(actions) == set(VERSIONS), "missing expert")
    streams = {k: {v["index"]: v for v in records} for k, records in actions.items()}
    for k, seq in streams.items():
        check(
            len(seq) == len(actions[k])
            and list(seq) == sorted(seq)
            and all(j >= 0 and v["base"] != v["choice"] for j, v in seq.items()),
            "invalid change",
        )
    committee = Committee(rule)
    path = []
    for j in sorted(set().union(*streams.values())):
        rows = {k: streams[k][j] for k in committee.active if j in streams[k]}
        if not rows:
            continue
        first = next(iter(rows.values()))
        fields = ("turn", "ask", "observation", "base")
        check(
            all(all(x[f] == first[f] for f in fields) for x in rows.values()),
            "unmatched prefix",
        )
        b = first["base"]
        picks = {k: rows[k]["choice"] if k in rows else b for k in committee.active}
        action = committee.step(j, b, picks)
        if action != b:
            path.append(rows[committee.active[0]])
    check(
        all(path == actions[k] for k in committee.active), "selected path unavailable"
    )
    return dict(
        witness=committee.active[0],
        survivors=list(committee.active),
        divergences=committee.log,
        changed=path != actions[BASE],
    )


def register(a):
    out = a / "search-vote"
    panel = load(a / "dev/settings.json")
    check(
        panel["split"] == "development"
        and len(panel["games"]) == 48
        and all(g["file"] == "train.json" for g in panel["games"]),
        "not development",
    )
    inputs = [
        "dev/settings.json",
        "uniform-recheck/settings.json",
        "uniform-recheck/audit.json",
        "v136/jepa_first_choice.py",
    ]
    engine = digest(a / "actor-segments")
    position = digest(a / "position.pt")
    check(
        load(a / "uniform-recheck/audit.json")["audit"]["native_replays"] == 95,
        "unverified control",
    )
    for f, h in panel["checksums"].items():
        if f in ("actor", "train.json", "names.json", "v115.json"):
            check(digest(Path(f)) == h, "changed host")
    for k, v in VERSIONS.items():
        settings = load(a / k / "settings.json")
        cfg = settings["cfg"]
        check(
            settings["schedule"] == digest(a / "dev/settings.json")
            and cfg["actor_sha256"] == engine
            and cfg["position_sha256"] == position
            and cfg["segments"]
            and cfg["watch"]
            and cfg["condition"]
            and cfg["memo"],
            "nonmatching player " + k,
        )
        for path, h in cfg["code_sha256"].items():
            name = f"v{v}/" + path
            check(digest(a / name) == h, "source drift " + name)
            inputs.append(name)
        inputs.extend(k + "/" + f for f in ("settings.json", "result.json"))
        inputs.extend(f"{k}/{i:03}-{s}.json.gz" for i in range(48) for s in (0, 1))
    manifest(
        out,
        dict(
            source={
                k: digest(HERE / k)
                for k in ("jepa_search_vote.py", "test_jepa_search_vote.py")
            },
            inputs={p: digest(a / p) for p in inputs},
            versions=VERSIONS,
            order=list(VERSIONS),
            rules=list(RULES),
            family=FAMILY,
            simulator=engine,
            position=position,
            primary="Supplement versus resources with both seats and whole-deal resampling. The leading live player gets its preferred change. If it keeps v115, two different active families may agree to supply a change. The chosen move eliminates all players that chose differently.",
            secondary="Plurality by head count, allowing a single additional proposal, and requiring support across two families even for a change by the leader. Development comparison only. Errors and draws are nonwins. Replay the primary new trajectories in the original native engine.",
        ),
    )
    return out, panel["games"]


def run(a, out, games):
    plan = digest(out / "settings.json")
    inputs = load(out / "settings.json")["inputs"]
    events = []
    for i, g in enumerate(games):
        for s in (0, 1):
            seq = {}
            for k in VERSIONS:
                name = f"{k}/{i:03}-{s}.json.gz"
                check(digest(a / name) == inputs[name], "changed trajectory")
                row = load(a / name)
                check(
                    row["seat"] == s
                    and row["seed"] == g["seed"]
                    and row.get("matchup", g) == g,
                    "wrong game",
                )
                seq[k] = row["changes"]
            events.append({rule: replay(rule, seq) for rule in RULES})
    manifest(out / "choices", dict(plan=plan, events=events))
    print("Locked", digest(out / "choices/settings.json"), flush=True)
    rows = []
    for j, choices in enumerate(events):
        i, s = divmod(j, 2)
        ends = {}
        for k in VERSIONS:
            name = f"{k}/{i:03}-{s}.json.gz"
            check(digest(a / name) == inputs[name], "changed result")
            ends[k] = load(a / name)["end"]
        for rule, v in choices.items():
            end = ends[v["witness"]]
            check(
                all(
                    all(
                        ends[k].get(f) == end.get(f)
                        for f in ("error", "turn", "winner", "life")
                    )
                    for k in v["survivors"]
                ),
                "ambiguous endpoint",
            )
            ends[rule] = end
        rows.append(
            dict(
                deal=i,
                seat=s,
                wins={
                    k: int("error" not in e and e.get("winner") == s)
                    for k, e in ends.items()
                },
                errors=[k for k, e in ends.items() if "error" in e],
            )
        )
    col = lambda k: [r["wins"][k] for r in rows]
    for k in VERSIONS:
        check(
            sum(col(k)) == load(a / k / "result.json")["outcomes"]["wins"],
            "wrong reference",
        )
    stats = {
        k: dict(
            **compare(col(k), col(BASE)),
            errors=sum(k in r["errors"] for r in rows),
            changed=sum(d[k]["changed"] for d in events),
            selected=dict(Counter(d[k]["witness"] for d in events)),
        )
        for k in RULES
    }
    manifest(
        out / "comparison",
        dict(
            plan=plan,
            choices=digest(out / "choices/settings.json"),
            rows=rows,
            result=stats,
        ),
    )
    print(stats, flush=True)


def verify(a, out, games):
    from jepa_match import partial

    choices = load(out / "choices/settings.json")
    report = load(out / "comparison/settings.json")
    check(
        choices["plan"] == report["plan"] == digest(out / "settings.json")
        and report["choices"] == digest(out / "choices/settings.json"),
        "bad vote report",
    )
    checks = {}
    for j, record in enumerate(choices["events"]):
        x = record["supplement"]
        if not x["changed"]:
            continue
        i, s = divmod(j, 2)
        path = f"{x['witness']}/{i:03}-{s}.json.gz"
        d = load(a / path)
        if "error" in d["end"]:
            continue
        end = partial(games[i], d, len(d["changes"]))
        check(
            end.get("winner") == d["end"].get("winner") and "error" not in end,
            "replay mismatch",
        )
        checks[path] = dict(file=digest(a / path), prompts=d["prompts"], end=end)
        print("Replayed", path, flush=True)
    manifest(
        out / "audit",
        dict(comparison=digest(out / "comparison/settings.json"), checks=checks),
    )
    print("Replayed", len(checks), "new games")


if __name__ == "__main__":
    a = Path(sys.argv[1])
    out, games = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        run(a, out, games)
        if "--verify" in sys.argv:
            verify(a, out, games)
