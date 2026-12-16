"""Verify the v16 manifest, matched games, exported weights and fixed-board predictions."""

import argparse
from collections import Counter, defaultdict
from hashlib import sha256
import json
import math
from pathlib import Path

import torch
from torch.nn import functional as F
from report_catalog import check_policy, compare, completion, outcomes
from run_catalog import interventions, matchups
from train_strategy import models, prepare, load_games, target


def schedule(path, manifest, mode, deals=6, offset=0, probes=0):
    training = mode == "strategy"
    expected = {}
    for n, pair in matchups(manifest, "train" if training else "test", offset):
        for j in range(deals):
            seed = (16000000 if training else 14100000) + 10000 * offset + 100 * n + j
            for seat in [0, 1] if mode == "arena" else [2]:
                expected[seed, seat, 0] = pair
    seen = {}
    failures = {}
    with path.open("rb") as src:
        for line in src:
            g = json.loads(line)
            key = g["seed"], g["seat"], g["probe"]
            if key in seen or expected.get(key) != g["pair"]:
                raise ValueError(f"unexpected game {key}")
            seen[key] = sha256(line).hexdigest()
            if training and not g["probe"]:
                for i in interventions(g, probes):
                    expected[g["seed"], 2, i] = g["pair"]
            if g["error"]:
                failures[key] = g["error"]
    if set(seen) != set(expected):
        raise ValueError(f"missing records in {path}")
    return seen, failures


def retries(root, manifest, name, *args):
    def read(suffix):
        return schedule(root / (name + suffix + ".jsonl"), manifest, *args)

    a, initial = read("")
    b, errors = read("-final")
    retry = {seed for seed, _, _ in initial}
    if any(b.get(k) != v for k, v in a.items() if k[0] not in retry):
        raise ValueError("retry changed a successful deal")
    return dict(
        initial=len(a),
        initial_errors=Counter(initial.values()),
        retried_deals=len(retry),
        final=len(b),
        completed=len(b) - len(errors),
        failures=[[*k, v] for k, v in errors.items()],
    )


@torch.no_grad()
def board_report(data, reference, positions, models_by_version):
    # Average over snapshots in each game first so a deck-out does not count
    # for more than a fast lethal attack.
    refs = {g["seed"]: g for g in reference}
    games = []
    for game in positions:
        ref = refs[game["seed"]]
        if game["error"] or ref["error"] or not game["boards"]:
            continue
        if (game["winner"], game["turn"], game["material"]) != (
            ref["winner"],
            ref["turn"],
            ref["material"],
        ):
            raise ValueError("board observation changed a game")
        games.append(game)
    scores = defaultdict(dict)
    for version, model in models_by_version.items():
        module = models(model)
        stats = defaultdict(list)
        for g in games:
            fmt = data["decks"][g["pair"][0]]["format"]
            x = torch.tensor([row for _, _, row in g["boards"]], dtype=torch.float32)
            y = torch.tensor([target(g["winner"], seat) for _, seat, _ in g["boards"]])
            if "input_limit" in model["combat"]["evaluator"]:
                x = x.clamp(-6, 6)
            z = module["value"](x).flatten()
            losses = [
                float(F.binary_cross_entropy_with_logits(z, y)),
                float((z.sigmoid() - y).square().mean()),
            ]
            stats[fmt].append(losses)
            stats["overall"].append(losses)
        for fmt, rows in stats.items():
            scores[version][fmt] = dict(
                games=len(rows),
                log_loss=sum(x for x, _ in rows) / len(rows),
                brier=sum(y for _, y in rows) / len(rows),
            )
    choices = [m["rows"] for g in games for m in g["menus"] if m["kind"] == "priority"]
    x = torch.tensor(choices, dtype=torch.float32)
    ranks = []
    for key in ["v15", "v16"]:
        net = models(models_by_version[key])["priority"]
        z = net(x.clamp(-6, 6) if key == "v16" else x).squeeze(-1)
        ranks.append(z[:, 1] > z[:, 0])
    return dict(
        games=len(games),
        boards=sum(len(g["boards"]) for g in games),
        metrics=scores,
        paired_priority_menus=len(choices),
        reversed_priority_preferences=int((ranks[1] != ranks[0]).sum()),
    )


def detail(data, arena):
    groups = defaultdict(list)
    for g in arena:
        groups[tuple(g["pair"])].append(g)
    results = []
    for pair, rows in sorted(groups.items()):
        decks = [data["decks"][i] for i in pair]
        results.append(
            dict(
                pair=pair,
                names=[d["name"] for d in decks],
                format=decks[0]["format"],
                **outcomes(rows),
            )
        )
    full = [r for r in results if r["wins"] + r["losses"] + r["draws"] == 12]
    w = sum(r["wins"] > r["losses"] for r in full)
    l = sum(r["wins"] < r["losses"] for r in full)
    return dict(
        matchups=results,
        ahead=w,
        behind=l,
        even=len(full) - w - l,
        sign_p=min(
            1.0,
            2 * sum(math.comb(w + l, i) for i in range(min(w, l) + 1)) / 2 ** (w + l),
        ),
        attack_menus=sum(
            g["ranked_attacks"][g["seat"]] for g in arena if not g["error"]
        ),
        value_changes=sum(
            g["joint_changes"][g["seat"]] for g in arena if not g["error"]
        ),
    )


def report(root):
    torch.set_num_threads(1)

    def read(name):
        return json.loads((root / (name + ".json")).read_text())

    def games(name):
        return list(load_games([root / (name + "-final.jsonl")]))

    data = read("decks")
    if len({tuple(sorted(x["main"].items())) for x in data["decks"]}) != len(
        data["decks"]
    ):
        raise ValueError("mainboard duplicated across schedules")
    runs = {
        name: retries(root, data, name, *spec)
        for name, spec in [
            ("train", ("strategy", 4, 2, 3)),
            ("trainb", ("strategy", 2, 3, 4)),
            ("reference15", ("baseline",)),
            ("boards", ("baseline",)),
            ("arena14", ("arena",)),
            ("arena15", ("arena",)),
        ]
    }
    schedule(root / "reference14-final.jsonl", data, "baseline")
    versions = {k: read(k) for k in ("v14", "v15", "v16")}
    prev, new = versions["v15"], versions["v16"]
    for k, v in prev.items():
        if k not in ("combat", "card_priority") and new[k] != v:
            raise ValueError(f"unexpected change to {k}")
    for k, v in prev["combat"].items():
        if k not in ("planner", "evaluator") and new["combat"][k] != v:
            raise ValueError(f"unexpected change to {k}")
    if new["card_priority"]["columns"] != prev["card_priority"]["columns"]:
        raise ValueError("feature order changed")
    for k in ("card_priority", "planner", "evaluator"):

        def head(d):
            return d[k] if k == "card_priority" else d["combat"][k]

        if head(prev)["input"] == head(new)["input"]:
            raise ValueError("unchanged network")
    training = new["strategy_training"]
    records, counts = prepare(
        data, load_games([root / "train-final.jsonl", root / "trainb-final.jsonl"])
    )
    if any(training[key] != v for key, v in counts.items()):
        raise ValueError("checkpoint counts disagree")
    training_decks = {i for _, g, _ in records for i in g["pair"]}
    if training_decks != {
        i for i, d in enumerate(data["decks"]) if d["split"] == "train"
    }:
        raise ValueError("incomplete training deck coverage")
    del records
    board = board_report(data, games("reference15"), games("boards"), versions)
    comparisons = {}
    for v in ["14", "15"]:
        base = games("reference" + v)
        arena = games("arena" + v)
        result = compare(data, base, arena)
        result["audit"] = check_policy(new, base, arena, versions["v" + v])
        if result != read("report" + v):
            raise ValueError("arena summary mismatch")
        result["by_matchup"] = detail(data, arena)
        comparisons["v" + v] = result
    return dict(
        runs=runs,
        training=training,
        boards=board,
        arena=comparisons,
        training_decks=len(training_decks),
        held_out_decks=len(data["decks"]) - len(training_decks),
    )


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("directory", type=Path)
    print(
        json.dumps(
            report(cli.parse_args().directory),
            indent=2,
            sort_keys=True,
            allow_nan=False,
        )
    )
