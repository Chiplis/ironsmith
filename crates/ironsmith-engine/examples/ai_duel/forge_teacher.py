"""Run the Forge-teacher pipeline end to end, across deck sets.

1. Record Forge-vs-Forge games as labelled menus.
2. Train v115's base policy to imitate Forge (sources filtered and weighted).
3. DAgger rounds: the candidate plays, Forge labels the positions it reaches,
   data aggregates, the policy retrains.
4. After every stage: score against Forge and against v115 (the base of the
   bundled Guide Long, which departs from it on ~0.3% of prompts) on every
   deck set, plus agreement with Forge by decision kind and handler.
5. Outcome rounds: the candidate explores while Forge still labels; training
   mixes the game result (policy gradient) with a shrinking imitation term,
   so it can move past Forge without forgetting it.

Candidates are v115 with Forge-trained base weights ("v115:POLICY.json").
Every artifact goes in --work: games, policies, reports and summary.json.
Run with a Python that has PyTorch.
"""
import argparse
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
SETS = ["basic", "spells", "mechanics", "advanced", "extended", "interactive"]


def ai_duel(binary, args, out=None):
    with open(out, "w") if out else open("/dev/null", "w") as sink:
        done = subprocess.run([str(binary), *map(str, args)],
                              stdout=sink if out else subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if done.returncode:
        sys.exit(f"ai_duel {' '.join(map(str, args))} failed:\n{done.stderr}")
    return done.stdout


def collect(binary, mode, sets, games, seed, extra, work, name, workers):
    """One file per deck set, run in parallel; returns the files."""
    jobs = [(s, work / f"{name}-{s}.jsonl") for s in sets]
    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(lambda job: ai_duel(binary, ["forge-teacher", mode, job[0], games, seed, *extra],
                                          job[1]), jobs))
    return [path for _, path in jobs]


def bench(binary, sets, player, rival, pairs, workers):
    def one(s):
        result = json.loads(ai_duel(binary, ["forge-teacher", "bench", s, pairs, 1, player, rival]))
        return s, {"score": result["score"], "errors": result["errors"]}
    with ThreadPoolExecutor(workers) as pool:
        scores = dict(pool.map(one, sets))
    scores["mean"] = sum(v["score"] for v in scores.values()) / len(sets)
    return scores


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", type=Path,
                        default=HERE.parents[3] / "target/release/examples/ai_duel")
    parser.add_argument("--decks", nargs="+", choices=SETS, default=SETS)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--record-games", type=int, default=200, help="per deck set")
    parser.add_argument("--dagger-rounds", type=int, default=3)
    parser.add_argument("--dagger-games", type=int, default=100, help="per deck set and round")
    parser.add_argument("--outcome-rounds", type=int, default=2)
    parser.add_argument("--outcome-games", type=int, default=100, help="per deck set and round")
    parser.add_argument("--imitation-floor", type=float, default=0.3,
                        help="imitation weight reached by the last outcome round")
    parser.add_argument("--bench-pairs", type=int, default=50, help="per deck set and rival")
    parser.add_argument("--profile", default="forge", help="Forge profile to imitate and play")
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--pass-weight", type=float, default=0.3)
    parser.add_argument("--partial", type=Path, help="handler names marked partial in the port")
    parser.add_argument("--workers", type=int, default=3)
    parser.add_argument("--skip-baseline", action="store_true")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    common = ["--epochs", args.epochs, "--pass-weight", args.pass_weight]
    if args.partial:
        common += ["--partial", args.partial]
    seed = 1_000_000  # Bench seeds stay below this; training games never reuse them.
    summary_path = args.work / "summary.json"
    summary = {"decks": args.decks, "profile": args.profile, "stages": []}

    def score(name, player, extra=None):
        entry = {"stage": name, "player": player,
                 "vs_forge": bench(args.binary, args.decks, player, args.profile, args.bench_pairs, args.workers),
                 "vs_v115": bench(args.binary, args.decks, player, "v115", args.bench_pairs, args.workers)
                 if player != "v115" else None}
        entry.update(extra or {})
        summary["stages"].append(entry)
        summary_path.write_text(json.dumps(summary, indent=2) + "\n")
        v115 = entry["vs_v115"]["mean"] if entry["vs_v115"] else 0.5
        print(f"{name}: vs Forge {entry['vs_forge']['mean']:.3f}, vs v115 {v115:.3f}", file=sys.stderr, flush=True)

    def fit(name, games, policy, extra):
        done = subprocess.run([sys.executable, str(HERE / "train_forge.py"), *map(str, games), "--out", str(policy),
                               *map(str, common + extra)], capture_output=True, text=True)
        if done.returncode:
            sys.exit(f"train_forge failed:\n{done.stderr}")
        report = json.loads(done.stdout)
        (args.work / f"{policy.stem}.report.json").write_text(done.stdout)
        final = report["final"]
        info = {"policy": str(policy), "agreement": final["agreement"], "by_kind": final["by_kind"],
                "by_handler": final["by_handler"]}
        if "played_matches_forge" in report["initial"]:
            info["candidate_matched_forge_on_own_states"] = report["initial"]["played_matches_forge"]
        score(name, f"v115:{policy}", info)

    if not args.skip_baseline:
        score("baseline-v115", "v115")
    games = collect(args.binary, "record", args.decks, args.record_games, seed, [args.profile],
                    args.work, "record", args.workers)
    seed += args.record_games
    policy = args.work / "policy-0.json"
    fit("imitation", games, policy, [])
    for r in range(1, args.dagger_rounds + 1):
        games += collect(args.binary, "dagger", args.decks, args.dagger_games, seed, [f"v115:{policy}"],
                         args.work, f"dagger-{r}", args.workers)
        seed += args.dagger_games
        nxt = args.work / f"policy-{r}.json"
        fit(f"dagger-{r}", games, nxt, ["--init", policy])
        policy = nxt
    for r in range(1, args.outcome_rounds + 1):
        games += collect(args.binary, "dagger", args.decks, args.outcome_games, seed,
                         [f"v115:{policy}", "--explore"], args.work, f"outcome-{r}", args.workers)
        seed += args.outcome_games
        weight = 1 - (1 - args.imitation_floor) * r / args.outcome_rounds
        nxt = args.work / f"policy-outcome-{r}.json"
        fit(f"outcome-{r}", games, nxt, ["--init", policy, "--imitation", weight])
        policy = nxt
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
