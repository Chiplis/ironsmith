"""Rebuild the v17 search, distillation and held-out full-game comparisons."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

import torch
from report_catalog import check_policy, compare
from report_strategy import detail, retries, schedule
from train_coach import KINDS, batch, check_label, metrics, prepare
from train_strategy import models


def verify_update(old, new):
    for k in old:
        if (
            k not in ("combat", "card_priority", "expert_iteration")
            and old[k] != new[k]
        ):
            raise ValueError("unexpected change to " + k)
    for k in old["combat"]:
        if k != "planner" and old["combat"][k] != new["combat"][k]:
            raise ValueError("unexpected combat change to " + k)
    if old["card_priority"]["columns"] != new["card_priority"]["columns"]:
        raise ValueError("feature order changed")
    for kind, a, b in (
        ("priority", old["card_priority"], new["card_priority"]),
        ("attack", old["combat"]["planner"], new["combat"]["planner"]),
    ):
        if bool(new["expert_iteration"]["epochs"][kind]) != (a["input"] != b["input"]):
            raise ValueError("unexpected weights for " + kind)


def search_audit(reference, arena, versions):
    base = {g["seed"]: g for g in reference}
    rows = []
    counts = Counter()
    skipped = Counter()
    for game in arena:
        if game["error"]:
            continue
        search = game["search"]
        skipped.update(search["skips"])
        changes = 0
        by_kind = Counter()
        for lesson in search["lessons"]:
            delta, short = check_label(lesson)
            m = lesson["menu"]
            by_kind[m["kind"]] += 1
            if (
                m["p"] != game["seat"]
                or m["kind"] not in KINDS
                or by_kind[m["kind"]] > 2
                or m["alt"]
            ):
                raise ValueError("invalid search intervention")
            rows.append((False, m, delta))
            changes += lesson["chosen"]
            counts["follow_changed_pick"] += int(short != lesson["chosen"])
            counts["terminal"] += lesson["terminal"]
            counts["follow"] += lesson["follow"]
        counts.update(by_kind)
        counts["changed"] += changes
        counts["games_changed"] += int(changes > 0)
        before = base[game["seed"]]
        if not changes and not before["error"]:
            if any(before[k] != game[k] for k in ("turn", "material", "winner")):
                raise ValueError("unchanged search path diverged from baseline")
            counts["verified_unchanged_games"] += 1
        elif not before["error"]:
            counts["winner_flips"] += int(before["winner"] != game["winner"])
    # Fixed pairs collected with v16 on both seats. This ranks two options
    # before live timing overrides and the combat response blend.
    pairs = batch(rows, None)
    scores = {}
    for name, model in versions.items():
        net = models(model)
        scores[name] = {k: metrics(net, pairs, k) for k in KINDS}
    return dict(counts, skips=skipped, pair_proxy=scores)


def report(root):
    torch.set_num_threads(1)

    def read(name):
        return json.loads((root / (name + ".json")).read_text())

    def rows(name):
        with (root / (name + ".jsonl")).open() as f:
            return [json.loads(l) for l in f]

    data = read("decks")
    versions = {v: read(v) for v in ("v15", "v16", "round1", "v17")}
    runs = {}
    traces = []
    for i, (run, prev, current) in enumerate(
        [("first", "v16", "round1"), ("second", "round1", "v17")]
    ):
        prior = {g["seed"]: g for g in rows(run)}
        final = rows(run + "-final")
        traces.append(final)
        if len(prior) != len(final) or any(
            g != prior[g["seed"]] for g in final if not prior[g["seed"]]["error"]
        ):
            raise ValueError("unexpected training retry")
        runs[run] = dict(
            initial_errors=Counter(g["error"] for g in prior.values() if g["error"]),
            final_errors=Counter(g["error"] for g in final if g["error"]),
        )
        verify_update(versions[prev], versions[current])
        _, summary = prepare(data, traces)
        info = versions[current]["expert_iteration"]
        if info["search"] != summary or info["round"] != i + 1:
            raise ValueError("training count mismatch")
    used = {i for trace in traces for g in trace if g.get("lessons") for i in g["pair"]}
    arena = {}
    references, comparisons = {}, {}
    for v in ("15", "16"):
        name = "arena" + v
        schedule(root / ("reference" + v + "-final.jsonl"), data, "baseline")
        runs[name] = retries(root, data, name, "arena")
        ref = rows("reference" + v + "-final")
        games = rows(name + "-final")
        references[v] = ref
        comparisons[v] = games
        stats = compare(data, ref, games)
        stats["audit"] = check_policy(versions["v17"], ref, games, versions["v" + v])
        stats["by_matchup"] = detail(data, games)
        arena["v" + v] = stats
    runs["search"] = retries(root, data, "search", "arena", 2)
    first = rows("search-final")
    seeds = {g["seed"] for g in first}
    reference = references["16"]
    early = [g for g in reference if g["seed"] in seeds]
    initial = compare(data, early, first)
    extra = None
    online = first
    baseline = early
    if (root / "extended-final.jsonl").exists():
        runs["extended"] = retries(root, data, "extended", "arena", 6)
        online = rows("extended-final")
        saved = {(g["seed"], g["seat"]): g for g in online}
        if any(saved[g["seed"], g["seat"]] != g for g in first):
            raise ValueError("extension changed an earlier game")
        baseline = reference
        extra = compare(
            data,
            [g for g in reference if g["seed"] not in seeds],
            [g for g in online if g["seed"] not in seeds],
        )
    live = compare(data, baseline, online)
    live["audit"] = check_policy(versions["v16"], baseline, online, versions["v16"])
    live["search"] = search_audit(
        baseline, online, {k: versions[k] for k in ("v16", "round1", "v17")}
    )
    if extra is not None:
        live["by_matchup"] = detail(data, online)
    subset = compare(data, early, [g for g in comparisons["16"] if g["seed"] in seeds])
    return dict(
        training_decks=len(used),
        held_out_decks=sum(d["split"] == "test" for d in data["decks"]),
        runs=runs,
        training=versions["v17"]["expert_iteration"],
        first_fit=versions["round1"]["expert_iteration"],
        arena=arena,
        online_v16_against_v16=live,
        initial_search=initial,
        additional_search=extra,
        v17_first_deals=subset,
        sha256={
            k: sha256((root / (k + ".json")).read_bytes()).hexdigest()
            for k in [*versions, "decks"]
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    print(json.dumps(report(parser.parse_args().root), allow_nan=False, indent=2))
