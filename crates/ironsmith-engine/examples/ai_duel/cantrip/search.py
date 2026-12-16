"""Cantrip's sampled-world PUCT baseline backed by real IronSmith continuations."""

import json, gzip, subprocess, random, math, sys
from pathlib import Path
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import torch
from network import restore, decode
from rollouts import pairs


class Host:
    def __init__(self, file, pair, rival, mode="serve", *, actor="./actor"):
        self.proc = subprocess.Popen(
            [
                actor,
                mode,
                file,
                *map(str, pair),
                "v115.json",
                "names.json",
                f"v{rival}.json",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )

    def ask(self, *cmd):
        print(
            json.dumps(cmd, separators=(",", ":"), allow_nan=False),
            file=self.proc.stdin,
            flush=True,
        )
        raw = self.proc.stdout.readline()
        if not raw:
            raise RuntimeError(("actor failed", self.proc.wait()))
        return json.loads(raw)

    def close(self):
        self.proc.stdin.close()
        self.proc.stdout.close()
        if self.proc.wait():
            raise RuntimeError("native actor failed")


class Inference:
    def __init__(self, ckpt):
        self.net = restore(ckpt)
        self.names = [""] + json.loads(Path("names.json").read_text())

    @torch.no_grad()
    def __call__(self, rows):
        # Bucket by actual layout, batch leaves from separate hidden worlds.
        out = [None] * len(rows)
        groups = {}
        for i, r in enumerate(rows):
            if "truth" in r:
                raise ValueError("hidden labels in inference")
            x, start, k = decode(r["x"])
            groups.setdefault(len(x[0]), []).append((i, x, start, k))
        for group in groups.values():
            batch = tuple(torch.stack(b) for b in zip(*(x for _, x, _, _ in group)))
            value, policy, _, belief = self.net(*batch)
            for j, (i, x, start, k) in enumerate(group):
                probs = policy[j, start : start + k].softmax(0).numpy().astype(float)
                ids = torch.where((x[0] == 5) & (x[1] != 0))[0]
                # Convert per-name in-hand odds to a relative per-copy draw weight.
                weights = {}
                for t in ids.tolist():
                    copies = max(1, round(float(x[4][t, 0]) * 4))
                    weights[self.names[int(x[1][t])]] = (
                        math.exp(max(-2, min(2, float(belief[j, t])))) / copies**0.5
                    )
                if not np.isfinite(probs).all():
                    raise ValueError("invalid logits")
                out[i] = (float(value[j]), probs, weights)
        return out


class Node:
    def __init__(self, row, pred):
        self.row = row
        self.v, self.p, _ = pred
        self.n = np.zeros(len(self.p), int)
        self.s = np.zeros(len(self.p))
        self.children = {}
        self.bad = set()

    def select(self):
        q = np.divide(
            self.s, self.n, out=np.full(len(self.p), self.v), where=self.n != 0
        )
        score = q + 1.5 * self.p * math.sqrt(1 + self.n.sum()) / (1 + self.n)
        for i in self.bad:
            score[i] = -np.inf
        return int(score.argmax()) if len(self.bad) < len(score) else None


def backup(path, value, seat):
    for node, i in path:
        node.n[i] += 1
        node.s[i] += value if node.row["actor"] == seat else -value


def search(host, net, rng, root, pred, stats, worlds=4, simulations=4):
    roots = []
    for _ in range(worlds):
        d = host.ask("world", rng.getrandbits(56), pred[2])
        if "error" in d:
            stats["rejected_worlds"] += 1
            continue
        if d["x"] != root["x"] or d["actor"] != root["actor"]:
            raise ValueError("changed observation")
        roots.append(Node(d, pred))
        stats["worlds"] += 1
    for _ in range(simulations):
        pending = []
        for top in roots:
            path = []
            node = top
            while True:
                i = node.select()
                if i is None:
                    break
                path.append((node, i))
                if i in node.children:
                    child = node.children[i]
                    if isinstance(child, Node):
                        node = child
                        continue
                else:
                    child = host.ask("branch", i, node.row["node"])
                    if "error" in child:
                        stats["rejected_edges"] += 1
                        node.bad.add(i)
                        break
                if "winner" in child:
                    node.children[i] = child
                    backup(
                        path, 0.0 if child["winner"] is None else 1.0, child["winner"]
                    )
                else:
                    pending.append((path, child))
                break
        if pending:
            predictions = net([r for _, r in pending])
            for (path, child), v in zip(pending, predictions):
                node, i = path[-1]
                node.children[i] = Node(child, v)
                stats["max_depth"] = max(len(path), stats["max_depth"])
                backup(path, v[0], child["actor"])
    if not roots:
        return None
    n = sum(a.n for a in roots)
    s = sum(a.s for a in roots)
    if not n.sum():
        return None
    stats["visits"] += int(n.sum())
    return n.tolist(), [float(x / k) if k else None for x, k in zip(s, n)]


def game(host, net, seed, seat, budget=3, teach=False):
    row = host.ask("start", seed, seat)
    # Private deal seed never enters search sampling. Use a separate
    # deterministic stream indexed by public decision number and seat.
    rng = random.Random(124741 + seat)
    stats = Counter()
    samples = []
    attempts = 0
    while "winner" not in row and "error" not in row:
        stats["prompts"] += 1
        if stats["prompts"] > 750:
            row = {"error": "prompt budget"}
            break
        b = row["base"]
        pick = b
        if seat == 2 or row["actor"] == seat:
            stats["decisions"] += 1
            stats[row["ask"]] += 1
            pred = net([row])[0]
            pick = int(pred[1].argmax())
            if attempts < budget and row["turn"] >= 2 and pred[1][pick] < 0.96:
                attempts += 1
                result = search(host, net, rng, row, pred, stats)
                if result:
                    visits, q = result
                    move = max(
                        range(len(visits)), key=lambda i: (visits[i], pred[1][i])
                    )
                    stats["search_changes"] += int(move != pick)
                    stats["roots"] += 1
                    pick = (
                        rng.choices(range(len(visits)), visits)[0]
                        if teach and row["turn"] < 5
                        else move
                    )
                    if teach:
                        samples.append(dict(row, visits=visits, q=q))
            if pick != b:
                stats["changes"] += 1
        child = host.ask("play", pick)
        if "error" in child and pick != b:
            stats["fallback"] += 1
            child = host.ask("play", b)
        row = child
    return dict(
        seed=seed,
        seat=seat,
        winner=row.get("winner"),
        error=row.get("error"),
        end=row,
        rows=samples,
        stats=dict(stats),
    )


def experts(ckpt, n, workers):
    net = Inference(ckpt)
    folder = Path("experts")
    folder.mkdir(exist_ok=True)

    def task(i):
        f = folder / f"{i:03}.json.gz"
        if f.exists():
            return
        pair = pairs[i % len(pairs)]
        h = Host("train.json", pair, "115")
        try:
            g = game(h, net, 124200000 + 101 * i, 2, 6, True)
        finally:
            h.close()
        g["pair"] = pair
        with gzip.open(f, "wt") as output:
            json.dump([g], output)
        print(i, g["winner"], g["error"], g["stats"], flush=True)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(task, range(n)))


if __name__ == "__main__":
    experts(sys.argv[1], int(sys.argv[2]), int(sys.argv[3]))
