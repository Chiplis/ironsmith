"""Compare realized follow-ups with the two forecast paths that justified a plan."""

import argparse
from collections import Counter
import json
from pathlib import Path

from jepa_advantage import describe
from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest, model, unpack
from jepa_intent import policy
from jepa_worlds import fingerprint, manifest, read


def hand(row):
    """Acting player's visible hand, independent of card order."""
    d = unpack([bytes.fromhex(row["x"])])
    c = d["cats"][0]
    mask = (
        (d["kind"][0] == 3)
        & (c[:, 0] == model.LAYOUT["zones"].index("hand") + 1)
        & (c[:, 2] == 1)
    )
    return sorted(map(int, d["card"][0, mask]))


def compare(trial, prefix, follow, names):
    """Align by ordinal within the acting player's subsequent prompts this turn."""
    i = len(prefix) - 1
    trace = trial["trace"]
    action = False
    reached = i < len(trace)
    same_hand = False
    if reached:
        row = trace[i]
        same_hand = hand(row) == hand(prefix[-1])
        if i + 1 < len(trial["path"]):
            selected = policy(row)
            action = bool(
                row["ask"] == follow["ask"]
                and selected is not None
                and selected[0] == follow["rule"]
                and selected[1] == trial["path"][i + 1]
                and [describe(row, k, names) for k in (row["base"], selected[1])]
                == follow["names"]
            )
    exact = trace[: i + 1] == prefix
    if exact and not (
        action and same_hand and trial["path"][i + 1] == follow["chosen"]
    ):
        raise ValueError("policy diverged on identical visible sequence")
    return dict(reached=reached, action=action, hand=same_hand, exact=exact)


def run(root, out):
    folder = root / "intent-dev"
    report = json.loads((folder / "audit.json").read_text())
    panel = settings("development")
    if (
        report["split"] != "development"
        or report["config"] != digest(folder / "settings.json")
        or json.loads((root / "dev/settings.json").read_text()) != panel
        or json.loads((folder / "settings.json").read_text())["schedule"]
        != digest(root / "dev/settings.json")
    ):
        raise ValueError("unexpected development run")
    files = [
        folder / f"{i:03}-{seat}.json.gz"
        for i in range(len(panel["games"]))
        for seat in (0, 1)
    ]
    manifest(
        out,
        dict(
            audit=digest(folder / "audit.json"),
            sources={f.name: digest(f) for f in files},
            code=digest(__file__),
            names=digest("names.json"),
            texts=digest("texts.json"),
        ),
    )
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    counts = {k: Counter() for k in ("reached", "action", "hand", "exact")}
    records = []
    for j, f in enumerate(files):
        d = read(f)
        audit(d, panel["games"][j // 2], j % 2)
        probes = {p["index"]: p for p in d["probes"]}
        for p in d["probes"]:
            if "intent_from" not in p:
                continue
            parent = probes[p["intent_from"]]
            live = parent["intent"]["live"]
            i = next(i for i, row in enumerate(live) if row["index"] == p["index"])
            prefix = [row["row"] for row in live[: i + 1]]
            trials = [t for t in parent["trials"] if "values" in t]
            if fingerprint(prefix[-1]) != p["observation"] or len(trials) != 2:
                raise ValueError("unmatched follow-up")
            matches = [compare(t, prefix, p, names) for t in trials]
            for k in counts:
                counts[k][sum(m[k] for m in matches)] += 1
            records.append(
                dict(
                    file=f.name,
                    turn=p["turn"],
                    prompt=p["index"],
                    rule=p["rule"],
                    preceding=i,
                    matches=matches,
                )
            )
    if (
        len(files) != report["games"]
        or len(records) != report["contrasts"][0]["policy_counts"]["follow_up_changes"]
    ):
        raise ValueError("missing follow-ups")
    result = dict(counts=counts, followups=records)
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(len(records), counts)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    run(**vars(parser.parse_args()))
