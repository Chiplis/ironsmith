"""Run the Forge-teacher pipeline end to end.

1. Record Forge-vs-Forge games as labelled menus.
2. Train the policy to imitate Forge (sources filtered and weighted).
3. DAgger rounds: the policy plays, Forge labels the positions it reaches,
   data aggregates, the policy retrains.
4. After every policy: arena win rate against Forge, plus agreement with
   Forge by decision kind and handler (in each training report).
5. Outcome rounds: the policy explores in self-play while Forge still labels;
   training mixes the game result (policy gradient) with a shrinking
   imitation term, so it can move past Forge without forgetting it.

Every artifact goes in --work: games, policies, reports and summary.json.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
FLAGS = {"basic": [], "spells": ["--spells"], "mechanics": ["--mechanics"],
         "advanced": ["--advanced"], "extended": ["--extended"], "interactive": ["--interactive"]}


def ai_duel(binary, args, out=None):
    with (out.open("w") if out else subprocess.DEVNULL) as stream:
        done = subprocess.run([str(binary), *map(str, args)], stdout=stream if out else subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True)
    if done.returncode:
        sys.exit(f"ai_duel {' '.join(map(str, args))} failed:\n{done.stderr}")
    if done.stderr.strip():
        print(done.stderr.strip(), file=sys.stderr)
    return done.stdout


def arena(binary, decks, policy, pairs, seed, profile):
    result = json.loads(ai_duel(binary, [*FLAGS[decks], "arena", pairs, seed, policy, profile]))
    games = 2 * pairs
    return {"pairs": pairs, "wins": result["wins"], "draws": result["draws"],
            "losses": result["losses"], "win_rate": (result["wins"] + result["draws"] / 2) / games}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", type=Path,
                        default=HERE.parents[3] / "target/release/examples/ai_duel")
    parser.add_argument("--decks", choices=FLAGS, default="spells")
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--record-games", type=int, default=200)
    parser.add_argument("--dagger-rounds", type=int, default=3)
    parser.add_argument("--dagger-games", type=int, default=100)
    parser.add_argument("--outcome-rounds", type=int, default=2)
    parser.add_argument("--outcome-games", type=int, default=100)
    parser.add_argument("--imitation-floor", type=float, default=0.3,
                        help="imitation weight reached by the last outcome round")
    parser.add_argument("--arena-pairs", type=int, default=50)
    parser.add_argument("--profile", default="Default", help="Forge profile to imitate and play")
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--partial", type=Path, help="handler names marked partial in the port")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    common = ["--epochs", args.epochs] + (["--partial", args.partial] if args.partial else [])
    seed = 1_000_000  # Arena seeds stay below this; training games never reuse them.
    summary = {"decks": args.decks, "profile": args.profile, "stages": []}

    def stage(name, games, policy, extra):
        nonlocal seed
        report = json.loads(subprocess.run(
            [sys.executable, str(HERE / "train_forge.py"), *map(str, games), "--out", str(policy),
             *map(str, common + extra)], capture_output=True, text=True, check=True).stdout)
        score = arena(args.binary, args.decks, policy, args.arena_pairs, 1, args.profile)
        entry = {"stage": name, "policy": str(policy), "data": [str(g) for g in games],
                 "vs_forge": score, "agreement": report["final"]["agreement"],
                 "by_kind": report["final"]["by_kind"], "by_handler": report["final"]["by_handler"]}
        if "played_matches_forge" in report["initial"]:
            entry["student_matched_forge_on_own_states"] = report["initial"]["played_matches_forge"]
        summary["stages"].append(entry)
        (args.work / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(f"{name}: agreement {entry['agreement']:.3f}, vs Forge {score['win_rate']:.3f}", file=sys.stderr)

    games = [args.work / "record.jsonl"]
    ai_duel(args.binary, ["forge-teacher", "record", args.decks, args.record_games, seed, args.profile],
            games[0])
    seed += args.record_games
    policy = args.work / "policy-0.json"
    stage("imitation", games, policy, [])
    for r in range(1, args.dagger_rounds + 1):
        data = args.work / f"dagger-{r}.jsonl"
        ai_duel(args.binary, ["forge-teacher", "dagger", args.decks, args.dagger_games, seed, policy], data)
        seed += args.dagger_games
        games.append(data)
        nxt = args.work / f"policy-{r}.json"
        stage(f"dagger-{r}", games, nxt, ["--init", policy])
        policy = nxt
    for r in range(1, args.outcome_rounds + 1):
        data = args.work / f"outcome-{r}.jsonl"
        ai_duel(args.binary, ["forge-teacher", "dagger", args.decks, args.outcome_games, seed, policy,
                              "--explore"], data)
        seed += args.outcome_games
        games.append(data)
        weight = 1 - (1 - args.imitation_floor) * r / args.outcome_rounds
        nxt = args.work / f"policy-outcome-{r}.json"
        stage(f"outcome-{r}", games, nxt, ["--init", policy, "--imitation", weight])
        policy = nxt
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
