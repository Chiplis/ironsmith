"""Native self-play, Monte Carlo action fitting and paired UI arena. Run at repo root."""
import argparse
from array import array
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import time
from tempfile import TemporaryDirectory

from duels import schedule

LAB = Path(__file__).resolve().parent
sys.path.insert(0, str(LAB.parent))
from catalog_decks import source
from study_checkpoint import reconstruct

ASSETS = Path("crates/ironsmith-duel-ai")
UI = "ironsmith"
SHARED = (f"manual=4,value={LAB}/diverse-deep.bin,reader={LAB}/diverse-reader.bin,"
          f"cardvalue={ASSETS}/card-value-tuned.json")


def prepare(root):
    root.mkdir(parents=True, exist_ok=True)
    (root / "pilot.json").write_text(json.dumps(reconstruct(ASSETS, 115)))
    creatures = list(map(json.loads, (LAB / "creature-decks.jsonl").read_text().splitlines()))
    pauper = [d for d in map(json.loads, (LAB / "default-decks.jsonl").read_text().splitlines())
              if d["format"] == "pauper"]
    names = {name for d in creatures + pauper for name in d["main"]}
    cards = {}
    with open("cards.json") as stream:
        for line in stream:
            if line.lstrip().startswith("{"):
                card = json.loads(line.strip().rstrip(","))
                if card["name"] in names:
                    cards[card["name"]] = source(card)
    if names - cards.keys():
        raise ValueError(names - cards.keys())
    for name, decks in [("creatures", creatures), ("pauper", pauper)]:
        (root / f"{name}.json").write_text(json.dumps(dict(decks=decks, cards=cards)))


def native_training(args, pool, games, env):
    """Run one multithreaded collector per generation, preserving schedule order."""
    path = args.root / f"{args.mode}-{args.pool}.jsonl"
    cmd = [args.binary, "belief-play", pool, args.root / "pilot.json",
           LAB / "diverse-deep.bin", str(args.workers)]
    if args.mode == "update":
        cmd.append(args.root / "initial.json")
    start = time.monotonic()
    if path.exists():
        raise FileExistsError(path)
    # Failed or interrupted runs must never look like valid training sets.
    with TemporaryDirectory(dir=args.root) as directory:
        partial = Path(directory) / path.name
        with partial.open("xb") as out:
            subprocess.run(cmd, input=json.dumps(games).encode(), stdout=out, env=env,
                           check=True, timeout=args.timeout * len(games))
        completed = actions = 0
        with partial.open("rb") as stream:
            for (seed, pair), line in zip(games, stream, strict=True):
                row = json.loads(line)
                if row["seed"] != seed or row["pair"] != pair:
                    raise ValueError("native training schedule mismatch")
                if row["error"] is None and row["winner"] is not None:
                    completed += 1
                    actions += len(row["chosen"])
        os.link(partial, path)
    elapsed = time.monotonic() - start
    print(f"{completed}/{len(games)} games, {actions} actions, "
          f"{elapsed:.3f}s, {completed / elapsed:.2f} completed games/s")


def play(args):
    root = args.root
    training = args.mode in ("train", "update")
    pool = root / f"{args.pool}.json"
    size = len(json.loads(pool.read_text())["decks"])
    first = {"train": 713000000, "update": 715000000, "arena": 714000000}[args.mode]
    games = list(schedule(size, first, args.rounds))
    env = {k: v for k, v in os.environ.items() if not k.startswith("IRONSMITH_")}
    if training and not args.legacy and not args.retry:
        return native_training(args, pool, games, env)
    env.update(IRONSMITH_LONDON="1", IRONSMITH_MATCH_WEIGHTS=SHARED)
    if training:
        env["IRONSMITH_READER_RECORD"] = "1"
        bot = "basilisk:mc_train=1"
        if args.mode == "update":
            bot += f",lbs={root}/initial.json"
        seats = [[bot, bot]]
    else:
        challenger = f"{UI}:lbs={root}/q.json,retention={LAB}/diverse-retention.json,worlds={args.worlds}"
        seats = [[challenger, UI], [UI, challenger]]

    def run(entry):
        seed, pair = entry
        cmd = [args.binary, "head-to-head", pool, *map(str, pair), root / "pilot.json"]
        requests = "".join(json.dumps([seed, bots]) + "\n" for bots in seats)
        try:
            proc = subprocess.run(cmd, text=True, input=requests, capture_output=True,
                                  env=env, timeout=args.timeout, check=True)
            results = list(map(json.loads, proc.stdout.splitlines()))
            if [r["bots"] for r in results] != seats or any(r["seed"] != seed for r in results):
                raise ValueError("arena schedule mismatch")
        except subprocess.TimeoutExpired:
            return [dict(seed=seed, pair=pair, error="pair timeout", winner=None)] * len(seats)
        except subprocess.CalledProcessError as e:
            raise RuntimeError(e.stderr) from e
        for seat, result in enumerate(results):
            if training:
                result["chosen"] = [[m["seat"], m["state"] + m["items"][m["pick"]]["f"]]
                                    for menus in result.pop("menus") for m in menus
                                    if len(m["items"]) > 1]
            else:
                result["seat"] = seat
                result.pop("menus")
            for key in ("skips", "samples", "bots"):
                result.pop(key, None)
        return results

    path = root / f"{args.mode}-{args.pool}.jsonl"
    if args.retry:
        if training:
            raise ValueError("retry is for evaluation pairs")
        # The original runner flushes each row. Allow a longer retry to
        # start while later deals in the original schedule are still running.
        previous = []
        futures = {}
        with path.open() as stream, ThreadPoolExecutor(args.workers) as executor:
            for i, (seed, pair) in enumerate(games):
                for _ in range(2):
                    line = stream.readline()
                    deadline = time.monotonic() + args.timeout
                    while not line and args.follow and time.monotonic() < deadline:
                        time.sleep(2)
                        line = stream.readline()
                    if not line:
                        raise ValueError("incomplete schedule")
                    row = json.loads(line)
                    if row["seed"] != seed or row["pair"] != pair:
                        raise ValueError("schedule mismatch")
                    previous.append(row)
                if previous[-1]["error"] == "pair timeout":
                    futures[i] = executor.submit(run, games[i])
            if stream.readline():
                raise ValueError("schedule length mismatch")
            for i, future in futures.items():
                result = future.result()
                previous[2*i:2*i+2] = result
                print(games[i], [(r["winner"], r.get("ms"), r["error"]) for r in result], flush=True)
        with path.with_suffix(".retry.jsonl").open("x") as out:
            for row in previous:
                print(json.dumps(row, separators=(",", ":")), file=out)
        return
    with path.open("x") as out, ThreadPoolExecutor(args.workers) as executor:
        for i, results in enumerate(executor.map(run, games), 1):
            for r in results:
                print(json.dumps(r, separators=(",", ":")), file=out, flush=True)
            if i == 1 or i % 8 == 0:
                print(i, len(games), [(r["winner"], r.get("ms"), r["error"]) for r in results], flush=True)


def fit(root, final):
    import torch
    from torch import nn

    torch.manual_seed(42)
    torch.set_num_threads(1)
    # Keep only contiguous float32 buffers instead of a Python float
    # and a list reference for every scalar in the entire generation.
    features, labels = array("f"), array("f")
    games = 0
    for phase in (("train", "update") if final else ("train",)):
        with (root / f"{phase}-creatures.jsonl").open("rb") as stream:
            for game in map(json.loads, stream):
                games += 1
                if game["error"] or game["winner"] is None:
                    continue
                for actor, row in game["chosen"]:
                    if len(row) != 272:
                        raise ValueError("invalid action feature count")
                    features.extend(row)
                    labels.append(float(actor == game["winner"]))
    if not labels:
        raise ValueError("no completed self-play games with training examples")
    x = torch.frombuffer(features, dtype=torch.float32).view(-1, 272)
    y = torch.frombuffer(labels, dtype=torch.float32)
    model = nn.Sequential(nn.Linear(272, 32), nn.ReLU(), nn.Linear(32, 1), nn.Sigmoid())
    optim = torch.optim.AdamW(model.parameters(), lr=0.003)
    for _ in range(12):
        for idx in torch.randperm(len(x)).split(256):
            loss = nn.functional.mse_loss(model(x[idx]).flatten(), y[idx])
            optim.zero_grad()
            loss.backward()
            optim.step()
    w, b, v, c = [p.detach() for p in model.parameters()]
    data = dict(schema="duel-action-v1", w=w.tolist(), b=b.tolist(),
                v=v.flatten().tolist(), c=c.item(), check=[x[0].tolist(), model(x[0]).item()])
    (root / ("q.json" if final else "initial.json")).write_text(json.dumps(data, allow_nan=False))
    print(games, "games,", len(labels), "actions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("mode", choices=["prepare", "train", "bootstrap", "update", "fit", "arena"])
    parser.add_argument("--legacy", action="store_true", help="collect via individual arena processes")
    parser.add_argument("--follow", action="store_true", help="wait for the original schedule during retry")
    parser.add_argument("--retry", action="store_true", help="replay all timed-out pairs")
    parser.add_argument("--binary", default="target/release/examples/ai_duel")
    parser.add_argument("--workers", type=int, default=None)
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--pool", choices=["creatures", "pauper"], default="creatures")
    parser.add_argument("--worlds", type=int, default=6)
    parser.add_argument("--rounds", type=int, default=1)
    args = parser.parse_args()
    if args.workers is None:
        args.workers = min(os.cpu_count() or 1, 8) if args.mode in ("train", "update") else 5
    if not 1 <= args.workers <= 64 or args.timeout < 1:
        parser.error("expected 1–64 workers and a positive timeout")
    if args.mode in ("train", "update") and args.pool != "creatures":
        parser.error("Pauper decks are reserved for evaluation")
    if args.rounds < 1 or args.rounds > 1000 or not 2 <= args.worlds <= 24:
        parser.error("expected 1–1000 rounds and 2–24 worlds")
    if args.mode == "prepare":
        prepare(args.root)
    elif args.mode in ("fit", "bootstrap"):
        fit(args.root, args.mode == "fit")
    else:
        play(args)
