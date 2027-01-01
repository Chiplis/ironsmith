"""Local batched inference and outcome-driven self-play for ai_duel."""
import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import selectors
import socket
import subprocess
import tempfile
import time

import numpy as np
import torch
from torch.nn import functional as F

from duel_transformer import LAB, DuelTransformer, SCHEMA, encode, schedule
from belief import SHARED

BIN = "target/release/examples/ai_duel"
POOL = "target/belief/creatures.json"
PILOT = "target/belief/pilot.json"
VALUE = str(LAB / "diverse-deep.bin")


def fit_menu(obs):
    """Preserve all actions and prioritize referenced cards on crowded boards."""
    capacity = 63 - len(obs["actions"])
    if capacity < 0:
        raise ValueError("menu exceeds 63 legal actions")
    if len(obs["cards"]) <= capacity:
        return obs
    refs = {i for pair, _ in obs["actions"] for i in pair if i}
    order = sorted(range(1, len(obs["cards"])+1), key=lambda i: i not in refs)
    keep = sorted(order[:capacity])
    indices = {i: n+1 for n, i in enumerate(keep)}
    return dict(obs, cards=[obs["cards"][i-1] for i in keep],
                actions=[([indices.get(i, 0) for i in pair], f) for pair, f in obs["actions"]])


def batch(rows, device):
    b = len(rows)
    length = 16 * ((max(len(row[0]) for row in rows) + 15) // 16)
    ids = np.zeros((b, length, 4), dtype=np.int64)
    attrs = np.zeros((b, length, 48), dtype=np.float32)
    for i, (tokens, features, *_) in enumerate(rows):
        ids[i, :len(tokens)] = tokens
        attrs[i, :len(tokens)] = features
    return [torch.as_tensor(x, device=device) for x in
            (ids, attrs, np.asarray([r[2] for r in rows], np.float32),
             np.asarray([r[3] for r in rows], np.int64))]


class Server:
    def __init__(self, net, meta, device, training):
        self.net, self.meta, self.device = net, meta, device
        self.training = training
        self.samples = defaultdict(list)

    @torch.no_grad()
    def predict(self, requests):
        rows = [r[-1] for r in requests]
        logits, values = self.net(*batch(rows, self.device))
        probs = logits.softmax(-1).cpu().numpy()
        estimates = values[:, 0].sigmoid().cpu().numpy() if self.training else None
        for i, (conn, hist, seed, seat, row) in enumerate(requests):
            tokens, features, _, _, start = row
            if self.training:
                rng = np.random.default_rng([seed, len(self.samples[seed])])
                slot = int(rng.choice(len(probs[i]), p=probs[i]))
                self.samples[seed].append((seat, row, slot, probs[i, slot], estimates[i]))
            else:
                slot = int(probs[i].argmax())
            hist[seat].append((tokens[slot][1], features[slot]))
            conn.sendall(bytes([slot - start]))

    def prepare(self, obs, hist):
        if self.meta.get("full"):
            obs = fit_menu(obs)
        return encode(obs, hist, self.meta["cards"], self.meta["phases"])

    def run(self, job):
        self.samples.clear()
        self.net.eval()
        with tempfile.TemporaryDirectory(dir="/tmp") as tmp, socket.socket(socket.AF_UNIX) as sock, \
                selectors.DefaultSelector() as sel, ThreadPoolExecutor(1) as worker:
            path = tmp + "/actor"
            sock.bind(path)
            sock.listen(128)
            sel.register(sock, selectors.EVENT_READ)
            env = {k: v for k, v in os.environ.items() if not k.startswith("IRONSMITH_")}
            env.update(IRONSMITH_TRANSFORMER_SOCKET=path, IRONSMITH_TRANSFORMER_VALUE=VALUE)
            if self.meta.get("full"):
                env.update(IRONSMITH_TRANSFORMER_FULL="1", IRONSMITH_MATCH_WEIGHTS=SHARED)
            future = worker.submit(job, env)
            try:
                while not future.done():
                    requests = []
                    for key, _ in sel.select(0.05):
                        conn = key.fileobj
                        if conn is sock:
                            client, _ = sock.accept()
                            sel.register(client, selectors.EVENT_READ, (bytearray(), [[], []]))
                            continue
                        buf, hist = key.data
                        part = conn.recv(65536)
                        if not part:
                            sel.unregister(conn)
                            conn.close()
                            continue
                        buf.extend(part)
                        if buf[-1] != 10:
                            continue
                        seed, obs = json.loads(buf)
                        buf.clear()
                        seat = obs["seat"]
                        row = self.prepare(obs, hist[seat])
                        if row is None:
                            conn.sendall(b"\xff")
                        else:
                            requests.append((conn, hist, seed, seat, row))
                    if requests:
                        self.predict(requests)
                return future.result()
            finally:
                for key in list(sel.get_map().values()):
                    key.fileobj.close()


def collect(jobs, workers, env):
    cmd = [BIN, "belief-play", POOL, PILOT, VALUE, str(workers)]
    result = subprocess.run(cmd, input=json.dumps(jobs).encode(), env=env,
                            stdout=subprocess.PIPE, check=True)
    games = list(map(json.loads, result.stdout.splitlines()))
    if [(g["seed"], g["pair"]) for g in games] != [j[:2] for j in jobs]:
        raise ValueError("schedule mismatch")
    return games


def targets(games, samples):
    data = []
    for game in games:
        for (seat, row, slot, prob, value), (actor, pick, teacher, labels) in zip(
                samples[game["seed"]], game["positions"], strict=True):
            if seat != actor or slot != row[4] + pick:
                raise ValueError("misaligned game trace")
            data.append((row, slot, row[4] + teacher, prob, value,
                         [float(seat == game["winner"]), *labels]))
    return data


def update(net, opt, data, device, seed):
    net.train()
    rng = np.random.default_rng(seed)
    rng.shuffle(data)
    data.sort(key=lambda r: (len(r[0][0])-1)//16)
    chunks = [data[i:i+64] for i in range(0, len(data), 64)]
    rng.shuffle(chunks)
    losses = []
    for chunk in chunks:
        rows, actions, teachers, old, values, y = zip(*chunk)
        logits, scores = net(*batch(rows, device))
        actions, teachers, old, values, y = [
            torch.as_tensor(np.asarray(x), device=device, dtype=dtype)
            for x, dtype in zip((actions, teachers, old, values, y),
                                (torch.long, torch.long, torch.float, torch.float, torch.float))]
        # Clipped on-policy update with a pilot imitation term for stability.
        prob = logits.softmax(-1).gather(1, actions[:, None]).flatten()
        ratio = prob / old.clamp_min(1e-8)
        advantage = y[:, 0] - values
        gain = torch.minimum(ratio * advantage, ratio.clamp(.8, 1.2) * advantage)
        loss = (-gain.mean() + .12 * F.cross_entropy(logits, teachers)
                + .4 * F.binary_cross_entropy_with_logits(scores[:, 0], y[:, 0])
                + .1 * F.binary_cross_entropy_with_logits(scores[:, 1:], y[:, 1:]))
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(net.parameters(), 1.)
        opt.step()
        losses.append(loss.detach())
    mean = torch.stack(losses).mean().item()
    if not np.isfinite(mean):
        raise ValueError("nonfinite loss")
    return mean


def mixed_jobs(size, seed, count, done, ui_done, total):
    deals = list(schedule(size, seed, 1+count//(size*size)))[:count]
    remaining_ui = total//2 - ui_done
    remaining_self = total - total//2 - (done-ui_done)
    n_ui = min(remaining_ui, max(count//2, count-remaining_self))
    jobs = []
    assigned = 0
    for i, (key, pair) in enumerate(deals):
        if (i+1)*n_ui//count > assigned:
            jobs.append((key, pair, (ui_done+assigned)%2))
            assigned += 1
        else:
            jobs.append((key, pair))
    return jobs


def train(args, server, ckpt):
    opt = torch.optim.AdamW(server.net.parameters(), lr=1e-5)
    if "optimizer" in ckpt:
        opt.load_state_dict(ckpt["optimizer"])
    done = ckpt.get("completed", 0)
    seed = ckpt.get("next_seed", args.first)
    size = len(json.loads(Path(POOL).read_text())["decks"])
    ui_done = ckpt.get("ui_done", 0)
    while done < args.games:
        t0 = time.monotonic()
        n = min(args.generation, args.games - done)
        jobs = list(schedule(size, seed, 1+n//(size*size)))[:n]
        if args.mixed:
            jobs = mixed_jobs(size, seed, n, done, ui_done, args.games)
        results = server.run(lambda env: collect(jobs, args.workers, env))
        games = []
        ui_wins = ui_played = 0
        for g, job in zip(results, jobs, strict=True):
            if g["error"] or g["winner"] not in (0, 1):
                continue
            expected = {0, 1} if len(job)==2 else {1-job[2]}
            actual = {x[0] for x in g.get("positions", [])}
            if actual != expected:
                if args.mixed:
                    raise ValueError(f"incorrect seats {actual} for {job}")
                continue
            if len(job)==3:
                ui_played += 1
                ui_wins += g["winner"] != job[2]
            games.append(g)
        ui_done += ui_played
        if not games:
            raise ValueError("no valid self-play games")
        data = targets(games, server.samples)
        t1 = time.monotonic()
        loss = update(server.net, opt, data, args.device, seed)
        done += len(games)
        seed += 2*n
        metrics = dict(completed=done, scheduled=n, accepted=len(games), positions=len(data),
                       changed=sum(r[1] != r[2] for r in data), loss=loss,
                       play_s=t1-t0, train_s=time.monotonic()-t1)
        metrics.update(ui_games=ui_played, wins_vs_ui=ui_wins)
        state = dict(**server.meta, completed=done, next_seed=seed, ui_done=ui_done,
                     model=server.net.state_dict(), optimizer=opt.state_dict(), metrics=metrics)
        torch.save(state, args.root/"pending.pt")
        os.replace(args.root/"pending.pt", args.root/"latest.pt")
        with (args.root/"metrics.jsonl").open("a") as f:
            print(json.dumps(metrics), file=f)
        print(metrics, flush=True)


def arena(args, server):
    from belief_report import summarize
    seats = [["transformer", "ironsmith"], ["ironsmith", "transformer"]]
    size = len(json.loads(Path(POOL).read_text())["decks"])
    jobs = list(schedule(size, args.arena_first, args.rounds))
    if args.limit:
        jobs = jobs[:args.limit]

    def play(entry):
        seed, pair = entry
        cmd = [BIN, "head-to-head", POOL, *map(str, pair), PILOT]
        requests = "".join(json.dumps([seed, bots]) + "\n" for bots in seats)
        proc = subprocess.run(cmd, input=requests, text=True, stdout=subprocess.PIPE,
                              env=env, check=True)
        rows = list(map(json.loads, proc.stdout.splitlines()))
        for seat, (row, bots) in enumerate(zip(rows, seats, strict=True)):
            if row["bots"] != bots or row["seed"] != seed or row["pair"] != pair:
                raise ValueError("arena deal mismatch")
            trace = row.pop("transformer")
            if any(x[0] != seat for x in trace) or row["belief"][seat ^ 1] != [0, 0, 0]:
                raise ValueError("incorrect arena controller")
            row.update(seat=seat, decisions=len(trace), changed=sum(x[1] != x[2] for x in trace))
            for k in ("menus", "samples", "skips"):
                row.pop(k, None)
        return rows

    def evaluate(settings):
        nonlocal env
        env = dict(settings, IRONSMITH_LONDON="1", IRONSMITH_MATCH_WEIGHTS=SHARED)
        rows = []
        with ThreadPoolExecutor(min(8, args.workers)) as pool, (args.root/"arena.jsonl").open("w") as f:
            for pair in pool.map(play, jobs):
                for row in pair:
                    print(json.dumps(row), file=f, flush=True)
                rows.extend(pair)
                print(f"arena {len(rows)}/{len(jobs)*2}", flush=True)
        return rows

    env = None
    rows = server.run(evaluate)
    if not any(r["decisions"] for r in rows):
        raise ValueError("inactive transformer")
    # summarize expects search counters for both seats. This actor has no search.
    for r in rows:
        r["belief"][r["seat"]] = [0, 0, 0]
    stats = summarize(rows)
    stats.pop("probes_worlds_changes")
    stats.update(decisions=sum(r["decisions"] for r in rows),
                 changed=sum(r["changed"] for r in rows))
    (args.root/"arena.json").write_text(json.dumps(stats, indent=2)+"\n")
    print(stats)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--games", type=int, default=100000)
    p.add_argument("--first", type=int, default=720000000)
    p.add_argument("--generation", type=int, default=1024)
    p.add_argument("--workers", type=int, default=48)
    p.add_argument("--device", default="mps")
    p.add_argument("--arena", action="store_true")
    p.add_argument("--arena-first", type=int, default=730000000)
    p.add_argument("--rounds", type=int, default=1)
    p.add_argument("--limit", type=int)
    p.add_argument("--mixed", action="store_true")
    p.add_argument("--start", type=Path, default=Path("target/m3-transformer/m3.pt"))
    args = p.parse_args()
    torch.set_num_threads(1)
    args.root.mkdir(exist_ok=True, parents=True)
    path = args.root/"latest.pt"
    fresh = not path.exists() and not args.arena
    if fresh:
        path = args.start
    ckpt = torch.load(path, map_location="cpu", weights_only=True)
    if ckpt["schema"] != SCHEMA:
        raise ValueError("incompatible checkpoint")
    net = DuelTransformer()
    net.load_state_dict(ckpt["model"])
    meta = {k: ckpt[k] for k in ("schema", "cards", "phases", "parameters")}
    if fresh:
        ckpt = {}
    elif not args.arena and bool(ckpt.get("full")) != args.mixed:
        raise ValueError("cannot change the training policy on resume")
    meta["full"] = args.mixed or ckpt.get("full", False)
    server = Server(net.to(args.device), meta, args.device, not args.arena)
    if args.arena:
        arena(args, server)
    else:
        train(args, server, ckpt)


if __name__ == "__main__":
    main()
