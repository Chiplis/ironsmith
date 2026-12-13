"""Run expert iteration with a fixed value network and fresh deals per round."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import train
import train_plans
from train_value import BUNDLE


def summarize(path, first, count):
    searched = changed = games = 0
    with path.open() as records:
        for line in records:
            game = json.loads(line)
            if game["seed"] != first + games:
                raise ValueError("expert records are out of order")
            games += 1
            searched += sum(game["searched"])
            changed += sum(game["changed"])
    if games != count or not searched:
        raise ValueError("incomplete run or no combat search")
    return {"games": games, "first_seed": first, "searched": searched, "changed": changed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("duel", type=Path)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("output", type=Path, help="new directory for this run")
    parser.add_argument("--first", type=int, required=True)
    parser.add_argument("--games", type=int, default=320)
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--plans", action="store_true", help="learn joint attack and block declarations")
    parser.add_argument("--hard-labels", action="store_true",
                        help="with --plans, imitate the winner alone for a controlled comparison")
    parser.add_argument("--epochs", type=int, help="default 30 for plans, 6 for per-creature training")
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    if args.hard_labels and not args.plans:
        parser.error("--hard-labels requires --plans")
    if args.epochs is None:
        args.epochs = 30 if args.plans else 6
    if args.first < 0 or args.games < 5 or min(args.rounds, args.epochs) < 1:
        parser.error("use nonnegative seeds, at least five games and positive rounds and epochs")
    bundle = args.bundle
    state = json.loads(bundle.read_text())
    if state["schema"] != BUNDLE or state["policy"]["schema"] not in train.INPUTS:
        parser.error("provide a policy and value bundle from train_value.py")
    if "plans" in state["policy"] and not args.plans:
        parser.error("use --plans to resume a coordinated policy")
    duel = [args.duel.resolve()]
    if state["policy"]["schema"] == train.SPELL_SCHEMA:
        duel.append("--spells")
    mode = "plan-expert" if args.plans else "expert"
    args.output.mkdir(parents=True, exist_ok=False)
    for index in range(args.rounds):
        root = args.output / f"round-{index + 1}"
        root.mkdir()
        first = args.first + index * args.games
        data = root / "expert.jsonl"
        with data.open("w") as stream:
            subprocess.run([*duel, mode, str(args.games), str(first), bundle],
                           stdout=stream, check=True)
        report = summarize(data, first, args.games)
        policy = root / "policy.json"
        if args.plans:
            head = train_plans.fit(data, state["policy"], args.epochs, args.device,
                                   hard_labels=args.hard_labels)
            state["policy"]["plans"] = head
        else:
            subprocess.run([sys.executable, "-B", Path(train.__file__), data, policy,
                            "--init", bundle, "--epochs", str(args.epochs),
                            "--device", args.device], stdout=subprocess.DEVNULL, check=True)
            state["policy"] = head = json.loads(policy.read_text())
        head["training"]["expert"] = report
        standalone = dict(state["policy"])
        if "mechanics" in state:
            standalone["mechanics"] = state["mechanics"]
        policy.write_text(json.dumps(standalone, allow_nan=False) + "\n")
        bundle = root / "bundle.json"
        bundle.write_text(json.dumps(state, allow_nan=False) + "\n")
        print(json.dumps({"round": index + 1, **report,
                          "validation": head["training"]["final"]}), flush=True)


if __name__ == "__main__":
    main()
