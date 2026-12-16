"""Screen the first successful sample only. Always verify changes in a fresh world."""

import numpy as np
from jepa_breadth import MAX_WIDTH, options
from jepa_extension_player import sample, rate, next_step, POLICY as BASE
from jepa_path_player import Pilot, verify
from jepa_frontier import check
from jepa_triage import extend

POLICY = "switch-9"


def routed(plan, preview):
    return (
        dict(plan["controller"], screen=plan["screen"])
        if preview
        else plan["controller"]
    )


def score(trace, n, policy, plan):
    check(
        policy == POLICY and type(trace.get("preview")) is bool,
        "unrecognized screening policy",
    )
    return rate(trace, n, BASE, routed(plan, trace["preview"]))


class Broad(Pilot):
    rate = staticmethod(score)

    @staticmethod
    def options(row):
        return options(row)[3]

    def __init__(self, search, seat):
        super().__init__(search, seat, POLICY, {})

    def sample(self, host, salt, choices, turn):
        preview = not any("trace" in t for t in self.probes[-1]["trials"])
        result = sample(
            host,
            self.search.encoder,
            self.seat,
            turn,
            choices,
            salt,
            routed(self.search.weights, preview),
        )
        if "error" not in result:
            result["preview"] = preview
        return result


def audit_game(game, plan):
    counts = verify(game, POLICY, plan, rate=score, max_choices=1 + MAX_WIDTH)
    check(not game["cost"].get("hits", 0), "unregistered cache")
    for p in game["probes"]:
        valid = [r["trace"] for r in p["trials"] if "trace" in r]
        for i, t in enumerate(valid):
            check(t["preview"] is (i == 0), "wrong verification stage")
            stage = next_step(t, routed(plan, i == 0))
            if not i:
                x, e = np.array(t["x"])[None], np.array(t["end"])[None]
                keep = bool(extend(x, e, plan["screen"])[0])
                check(keep == (stage > 1), "unexpected depth")
                if not keep:
                    check(
                        len(valid) == 1 and p["chosen"] == p["choices"][0],
                        "change after rejection",
                    )
                    counts["screened"] += 1
                counts["previews"] += 1
            else:
                counts["verifications"] += 1
            counts["branches"] += len(t["x"])
            counts[f"requested_{stage}"] += 1
            counts["turns"] += len(t["x"]) + int((~np.array(t["end"])[:, :-1]).sum())
            counts["callbacks"] += sum(t["work"][-1])
    return counts
