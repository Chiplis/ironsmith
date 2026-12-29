"""Collect native UI demonstrations, then fit only their legal action labels."""
import argparse
import gzip
import json
import os
from pathlib import Path
import subprocess
import time

import torch
from torch.nn import functional as F

from duel_transformer import DuelTransformer, SCHEMA, encode, schedule, batches, fetch
from live_transformer import BIN, PILOT, POOL, SHARED, VALUE, batch, fit_menu


def settings():
    return dict({k: v for k, v in os.environ.items() if not k.startswith("IRONSMITH_")},
                IRONSMITH_MATCH_WEIGHTS=SHARED, IRONSMITH_LONDON="1")


def record(args, jobs):
    cmd = [args.binary, "belief-play", POOL, PILOT, VALUE, str(args.workers)]
    proc = subprocess.run(cmd, input=json.dumps(jobs).encode(), stdout=subprocess.PIPE,
                          env=dict(settings(), IRONSMITH_UI_EXPERT="1"), check=True)
    for (seed, pair), line in zip(jobs, proc.stdout.splitlines(), strict=True):
        g = json.loads(line)
        if (g["seed"], g["pair"]) != (seed, pair):
            raise ValueError("schedule mismatch")
        if g["error"] or g["winner"] not in (0, 1):
            print("skipping", seed, g["error"], flush=True)
            continue
        rows = g["positions"]
        if {r["seat"] for r in rows} != {0, 1} or any(
                not 0 <= r["pick"] < len(r["actions"]) for r in rows):
            raise ValueError("invalid UI trace")
        yield g, line


def check(args):
    jobs = list(schedule(8, 790000000, 1))[:4]
    results = list(record(args, jobs))
    if len(results) != len(jobs):
        raise ValueError("incomplete smoke test")
    for g, line in results:
        cmd = [args.binary, "head-to-head", POOL, *map(str, g["pair"]), PILOT]
        request = json.dumps([g["seed"], ["ironsmith", "ironsmith"]]) + "\n"
        plain = json.loads(subprocess.check_output(cmd, input=request, text=True, env=settings()))
        if plain["error"] or plain["winner"] != g["winner"]:
            raise ValueError("UI replay mismatch")
        print(g["seed"], g["pair"], g["winner"], len(g["positions"]), flush=True)


def collect(args):
    # Separate validation deals do not count toward the requested training total.
    size = len(json.loads(Path(POOL).read_text())["decks"])
    for split, first, count in (("valid", 781000000, 64), ("train", 780000000, args.games)):
        seed = first
        for offset in range(0, count, 128):
            path = args.root / f"{split}-{offset:05}.jsonl.gz"
            need = min(128, count-offset)
            if path.exists():
                with gzip.open(path) as f:
                    games = [json.loads(line)["seed"] for line in f]
                if len(games) != need or games[0] < seed:
                    raise ValueError("incompatible shard")
                seed = games[-1]+2
                continue
            start = time.monotonic()
            positions = 0
            with gzip.open(path.with_suffix(".tmp"), "wb", compresslevel=1) as f:
                while need:
                    jobs = list(schedule(size, seed, 1+need//(size*size)))[:need]
                    seed += 2*need
                    for g, line in record(args, jobs):
                        f.write(line+b"\n")
                        positions += len(g["positions"])
                        need -= 1
            os.replace(path.with_suffix(".tmp"), path)
            print(split, min(offset+128, count), positions, round(time.monotonic()-start, 1), flush=True)


def tensors(path, meta):
    # Cache numeric observations per shard, keeping peak memory independent of game count.
    cache = path.with_suffix(".pt")
    if cache.exists():
        return torch.load(cache, map_location="cpu", weights_only=True)
    rows, picks = [], []
    with gzip.open(path) as f:
        for line in f:
            game = json.loads(line)
            history = [[], []]
            for obs in game["positions"]:
                hist = history[obs["seat"]]
                row = encode(fit_menu(obs), hist, meta["cards"], meta["phases"])
                slot = row[4] + obs["pick"]
                hist.append((row[0][slot][1], row[1][slot]))
                rows.append(row)
                picks.append(slot)
    data = batch(rows, "cpu") + [torch.tensor(picks)]
    if not (data[0][torch.arange(len(picks)), data[-1], 0] == 6).all():
        raise ValueError("target outside legal menu")
    torch.save(data, cache.with_suffix(".pending"))
    os.replace(cache.with_suffix(".pending"), cache)
    return data


def run_shard(net, data, device, opt=None, rng=None):
    lengths = (data[0][:, :, 0] != 0).sum(1)
    plans = batches(lengths, torch.ones_like(lengths, dtype=torch.bool), 64, True, rng)
    net.train(opt is not None)
    totals = []
    with torch.set_grad_enabled(opt is not None):
        for plan in plans:
            *inputs, labels = [v.to(device) for v in fetch(data, plan)]
            logits, _ = net(*inputs)
            loss = F.cross_entropy(logits, labels)
            if opt is not None:
                opt.zero_grad(set_to_none=True)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(net.parameters(), 1.)
                opt.step()
            totals.append(torch.stack([loss.detach()*len(labels), (logits.argmax(-1)==labels).float().sum()]))
    loss, correct = torch.stack(totals).sum(0).tolist()
    if not 0 <= loss < float("inf"):
        raise ValueError("nonfinite expert loss")
    return dict(positions=len(lengths), ce=loss/len(lengths), accuracy=correct/len(lengths))


def train(args):
    root = args.root
    paths = sorted(root.glob("train-*.jsonl.gz"))
    if len(paths) != (args.games+127)//128:
        raise ValueError("incomplete collection")
    seeds = set()
    for path in paths:
        with gzip.open(path) as f:
            for line in f:
                game = json.loads(line)
                key = game["seed"]
                if key in seeds or not 780000000 <= key < 781000000:
                    raise ValueError("overlapping training games")
                seeds.add(key)
    if len(seeds) != args.games:
        raise ValueError("wrong training count")
    start = torch.load(args.start, map_location="cpu", weights_only=True)
    meta = {k: start[k] for k in ("cards", "phases", "parameters", "schema")}
    if meta["schema"] != SCHEMA:
        raise ValueError("incompatible model")
    valid = tensors(root/"valid-00000.jsonl.gz", meta)
    net = DuelTransformer().to(args.device)
    net.load_state_dict(start["model"])
    opt = torch.optim.AdamW(net.parameters(), lr=5e-5)
    resume = root/"resume.pt"
    epoch, offset, best = 1, 0, float("inf")
    if resume.exists():
        saved = torch.load(resume, map_location="cpu", weights_only=True)
        net.load_state_dict(saved["model"])
        opt.load_state_dict(saved["optimizer"])
        epoch, offset, best = saved["epoch"], saved["offset"], saved["best"]
    else:
        print("initial validation", run_shard(net, valid, args.device), flush=True)
    while epoch <= args.epochs:
        order = torch.randperm(len(paths), generator=torch.Generator().manual_seed(epoch)).tolist()
        for i in range(offset, len(paths)):
            data = tensors(paths[order[i]], meta)
            rng = torch.Generator().manual_seed(epoch*10000+i)
            stats = run_shard(net, data, args.device, opt, rng)
            print("fit", epoch, i+1, len(paths), stats, flush=True)
            if (i+1)%5 == 0:
                torch.save(dict(epoch=epoch, offset=i+1, best=best, model=net.state_dict(),
                                optimizer=opt.state_dict()), root/"restart.tmp")
                os.replace(root/"restart.tmp", resume)
        score = run_shard(net, valid, args.device)
        print("validation", epoch, score, flush=True)
        if score["ce"] < best:
            best = score["ce"]
            torch.save(dict(**meta, full=True, epoch=epoch, expert_games=len(seeds), validation=score,
                            model=net.state_dict()), root/"best.tmp")
            os.replace(root/"best.tmp", root/"latest.pt")
        epoch, offset = epoch+1, 0


def arena(args):
    import live_transformer as live
    live.BIN = args.binary
    saved = torch.load(args.root/"latest.pt", map_location="cpu", weights_only=True)
    model = DuelTransformer()
    model.load_state_dict(saved["model"])
    args.rounds, args.limit, args.arena_first = 1, None, 770000000
    live.arena(args, live.Server(model.to(args.device), saved, args.device, False))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("mode", choices=["check", "collect", "train", "arena"])
    p.add_argument("--binary", default=BIN)
    p.add_argument("--workers", type=int, default=8)
    p.add_argument("--games", type=int, default=10000)
    p.add_argument("--device", default="mps")
    p.add_argument("--epochs", type=int, default=3)
    p.add_argument("--start", type=Path, default=Path("target/m3-transformer/m3.pt"))
    args = p.parse_args()
    args.root.mkdir(exist_ok=True, parents=True)
    torch.set_num_threads(1)
    globals()[args.mode](args)


if __name__ == "__main__":
    main()
