"""Choose a continuing player at the first different move, before seeing any results."""

from pathlib import Path
import sys
import numpy as np
from jepa_frontier import check, digest, load
from jepa_worlds import manifest
from jepa_report import interval

HERE = Path(__file__).resolve().parent
ARMS = {
    "resources": "resources-segments",
    "jepa": "scale-jepa-dev",
    "control": "scale-control-dev",
}
RULES = ("agree", "agree_control", "add_jepa", "add_control", "majority")
ROUTES = {
    "agree": tuple(ARMS),
    "agree_control": tuple(ARMS),
    "majority": tuple(ARMS),
    "add_jepa": ("resources", "jepa"),
    "add_control": ("resources", "control"),
}


def choose(rule, base, picks):
    """The router sees only this prompt's recommendations and v115's choice."""
    check(rule in ROUTES and set(picks) == set(ROUTES[rule]), "missing expert")
    check(
        all(type(v) is int and v >= 0 for v in [base, *picks.values()]),
        "invalid action",
    )
    if len(set(picks.values())) == 1:
        return None
    original = picks["resources"]
    if original != base and rule != "majority":
        return "resources"
    if rule == "add_jepa":
        return "jepa"
    if rule == "add_control":
        return "control"
    if picks["jepa"] == picks["control"]:
        return "control" if rule == "agree_control" else "jepa"
    return "resources"


class Pilot:
    """Keep players synchronized up to their first disagreement, then keep only one."""

    def __init__(self, rule):
        check(rule in RULES, "unknown routing rule")
        self.rule = rule
        self.active = ROUTES[rule]
        self.event = None

    def act(self, index, base, offers):
        check(set(offers) == set(self.active), "wrong active experts")
        if self.event is not None:
            return offers[self.active[0]]
        source = choose(self.rule, base, offers)
        if source is not None:
            self.event = dict(index=index, base=base, picks=dict(offers), chosen=source)
            self.active = (source,)
            return offers[source]
        return offers["resources"]


def dispatch(rule, streams):
    """Use only actions at the current index. Identical actions require no arbitration."""
    agent = Pilot(rule)
    maps = {}
    for k in agent.active:
        changes = streams[k]
        check(
            [m["index"] for m in changes] == sorted(set(m["index"] for m in changes))
            and all(m["index"] >= 0 and m["choice"] != m["base"] for m in changes),
            "malformed path",
        )
        maps[k] = {m["index"]: m for m in changes}
    # Skip identical v115-only actions, which leave every policy active.
    for j in sorted(set().union(*maps.values())):
        entries = [m[j] for m in maps.values() if j in m]
        first = entries[0]
        check(
            all(
                all(row[k] == first[k] for k in ("base", "ask", "turn", "observation"))
                for row in entries
            ),
            "unaligned shared prompt",
        )
        base = first["base"]
        votes = {k: m[j]["choice"] if j in m else base for k, m in maps.items()}
        agent.act(j, base, votes)
        if agent.event is not None:
            return dict(
                **agent.event,
                turn=first["turn"],
                ask=first["ask"],
                observation=first["observation"],
            )
    return dict(chosen="resources", index=None)


def register(a):
    p = a / "scale-duels-38x25"
    spec = load(p / "settings.json")
    weights = load(p / "weights/settings.json")
    check(
        weights["plan"] == digest(p / "settings.json")
        and spec["arms"] == {k: ARMS[k] for k in spec["arms"]},
        "wrong comparison",
    )
    panel = load(a / "dev/settings.json")
    check(
        panel["split"] == "development"
        and len(panel["games"]) == 48
        and spec["schedule"] == digest(a / "dev/settings.json"),
        "not development",
    )
    inputs = [
        "scale-duels-38x25/settings.json",
        "scale-duels-38x25/weights/settings.json",
        "dev/settings.json",
        "uniform-recheck/settings.json",
        "uniform-recheck/audit.json",
        "scale-control-dev/audit.json",
    ]
    same = []
    for k, folder in ARMS.items():
        r = load(a / folder / "settings.json")
        c = r["cfg"]
        check(
            r["schedule"] == spec["schedule"]
            and c["actor_sha256"] == spec["actor"]
            and c["position_sha256"] == spec["position"]
            and c["profile"] == "resources"
            and c["segments"]
            and c["condition"],
            "different controller",
        )
        snapshot = "v39" if k == "resources" else "v55"
        for path, h in c.pop("code_sha256").items():
            check(digest(a / snapshot / path) == h, "changed code " + path)
            inputs.append(snapshot + "/" + path)
        if k != "resources":
            check(
                c.pop("transformer_sha256") == weights["models"][k]
                and c.pop("transformer") == spec["models"][k]
                and c.pop("texts_sha256") == spec["texts"]
                and c.pop("card_mode") == "paired",
                "wrong model",
            )
            for flag in ("develop", "endings", "intent"):
                check(c.pop(flag) is False, "extra policy")
            for flag in ("contrast", "impact"):
                check(c.pop(flag) is None, "extra evaluator")
        same.append(c)
        inputs.extend([folder + "/settings.json", folder + "/result.json"])
        inputs.extend(f"{folder}/{i:03}-{s}.json.gz" for i in range(48) for s in (0, 1))
    check(same[0] == same[1] == same[2], "different base settings")
    orig = load(a / "uniform-recheck/audit.json")
    ctrl = load(a / "scale-control-dev/audit.json")
    check(
        orig["plan"] == digest(a / "uniform-recheck/settings.json")
        and orig["audit"]["native_replays"] == ctrl["native_replays"] == 95,
        "need both reference audits",
    )
    out = a / "first-choice"
    manifest(
        out,
        dict(
            source={
                k: digest(HERE / k)
                for k in ("jepa_first_choice.py", "test_jepa_first_choice.py")
            },
            inputs={k: digest(a / k) for k in inputs},
            arms=ARMS,
            rules=list(RULES),
            design="Exploratory after observing overall scores. Until the first disagreement all experts make the identical choice. For agree, switch to the JEPA search only when both medium players want the same alternative and resources wants v115. Otherwise stay with resources. Lock the selected player for the rest of that game. No score or future actions as input to the gate. Count errors and draws as nonwins. Not a fresh strength test.",
            primary="Agree minus resources in all 96 development games against v115, resampling 48 whole deals. Secondary rules use the control instead after the same switch, either model alone, or majority vote without protecting a resources change.",
        ),
    )
    return out, panel["games"]


def compare(scores, ref):
    check(len(scores) == len(ref) == 96, "incomplete comparison")
    x = np.asarray(scores, dtype=int)
    y = x - np.asarray(ref, dtype=int)
    return dict(
        wins=int(x.sum()),
        reference=int(sum(ref)),
        gained=int((y > 0).sum()),
        lost=int((y < 0).sum()),
        **interval(y.reshape(48, 2).mean(1)),
    )


def run(a, out, games):
    plan = digest(out / "settings.json")
    inputs = load(out / "settings.json")["inputs"]
    selections = []
    for i, g in enumerate(games):
        for seat in (0, 1):
            streams = {}
            for k, folder in ARMS.items():
                name = f"{folder}/{i:03}-{seat}.json.gz"
                check(digest(a / name) == inputs[name], "changed result")
                r = load(a / name)
                check(
                    r["matchup"] == g
                    and r["seed"] == g["seed"]
                    and r["seat"] == seat
                    and g["file"] == "train.json",
                    "mispaired game",
                )
                streams[k] = r["changes"]
            selections.append({k: dispatch(k, streams) for k in RULES})
    manifest(out / "choices", dict(plan=plan, games=selections))
    print("Locked", digest(out / "choices/settings.json"), flush=True)
    results = []
    for j, picks in enumerate(selections):
        i, s = divmod(j, 2)
        scores = {}
        errors = {}
        for k, folder in ARMS.items():
            name = f"{folder}/{i:03}-{s}.json.gz"
            check(digest(a / name) == inputs[name], "changed result")
            g = load(a / name)
            errors[k] = "error" in g["end"]
            scores[k] = int(not errors[k] and g["end"].get("winner") == s)
        for k, q in picks.items():
            scores[k] = scores[q["chosen"]]
            errors[k] = errors[q["chosen"]]
            if q["index"] is None:
                check(
                    len({(scores[u], errors[u]) for u in ROUTES[k]}) == 1,
                    "unequal identical paths",
                )
        results.append(dict(deal=i, seat=s, scores=scores, errors=errors))

    def col(k):
        return [v["scores"][k] for v in results]

    overview = {}
    for k in (*ARMS, *RULES):
        overview[k] = dict(
            **compare(col(k), col("resources")),
            errors=sum(v["errors"][k] for v in results),
        )
        if k in ARMS:
            check(
                overview[k]["wins"]
                == load(a / ARMS[k] / "result.json")["outcomes"]["wins"],
                "different summary",
            )
        else:
            overview[k]["switches"] = sum(
                p[k]["chosen"] != "resources" for p in selections
            )
    contrast = compare(col("jepa"), col("control"))
    contrast["different_moves"] = sum(
        load(a / ARMS["jepa"] / f"{i:03}-{s}.json.gz")["changes"]
        != load(a / ARMS["control"] / f"{i:03}-{s}.json.gz")["changes"]
        for i in range(48)
        for s in (0, 1)
    )
    manifest(
        out / "comparison",
        dict(
            plan=plan,
            choices=digest(out / "choices/settings.json"),
            games=results,
            summary=overview,
            medium=contrast,
        ),
    )
    print(overview, contrast, flush=True)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    out, games = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        run(a, out, games)
