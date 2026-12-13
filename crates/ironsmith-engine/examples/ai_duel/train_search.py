"""Fit the defender response model and export matched search configurations."""
import argparse
import json
from pathlib import Path

import train_plans
import train_value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("games", type=Path, help="plan-expert games from the reference search agent")
    parser.add_argument("bundle", type=Path, help="coordinated bundle with the retrained evaluator")
    parser.add_argument("output", type=Path, help="new directory for both checkpoints")
    parser.add_argument("--epochs", type=int, default=40)
    parser.add_argument("--reply-weight", type=float, default=0.5)
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    state = json.loads(args.bundle.read_text())
    if (state["schema"] != train_value.BUNDLE or "plans" not in state["policy"]
            or state["value"]["schema"] != train_value.VALUE_SCHEMA):
        parser.error("expected a coordinated policy and evaluator")
    if not 0 < args.reply_weight <= 1 or args.epochs < 1:
        parser.error("use a reply weight in (0, 1] and positive epochs")
    args.output.mkdir(parents=True, exist_ok=False)
    response = train_plans.fit(args.games, state["policy"], args.epochs, args.device, opponent=True)
    state["opponent"] = response
    for name, weight in [("response", 0.), ("deep", args.reply_weight)]:
        state["reply_weight"] = weight
        (args.output / f"{name}.json").write_text(json.dumps(state, allow_nan=False) + "\n")
    print(json.dumps(response["training"], indent=2))


if __name__ == "__main__":
    main()
