"""Collect common search supervision and evaluate matched two-seat duels."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import gzip, json, random, sys, time
from search import Host, Inference, search
from evaluate import jobs
from volume import draws


def duel(host, nets, seed, candidate, limit, expert=False, simulations=4):
    row = host.ask("start", seed, candidate)
    rngs = [random.Random(124741 + i) for i in range(2)]
    stats = [Counter(), Counter()]
    samples = []
    streaming = False
    # Search each model only on its own turns and on independently sampled worlds.
    while "winner" not in row and "error" not in row:
        who = row["actor"]
        net = nets[who]
        rng = rngs[who]
        counter = stats[who]
        base = row["base"]
        pick = base
        counter["prompts"] += 1
        if sum(d["prompts"] for d in stats) > 1800:
            row = {"error": "prompt cap", "turn": row["turn"]}
            break
        if net is not None:
            counter[row["ask"]] += 1
            counter["history"] += int(bool(row.get("events")))
            counter["factored"] += int(row.get("factored", False))
            counter["alternative"] += int("alternative" in row)
            counter["sequences"] += int("sequence" in row)
            counter["with_abilities"] += int(bool(row.get("activations")))
            pred = net([row])[0]
            pick = int(pred[1].argmax())
            if (
                counter["attempts"] < limit
                and row["turn"] >= 2
                and pred[1][pick] < 0.96
            ):
                counter["attempts"] += 1
                result = search(
                    host, net, rng, row, pred, counter, simulations=simulations
                )
                if result:
                    visits, q = result
                    move = max(
                        range(len(visits)), key=lambda i: (visits[i], pred[1][i])
                    )
                    counter["roots"] += 1
                    counter["overrides"] += int(move != pick)
                    pick = (
                        rng.choices(range(len(visits)), visits)[0]
                        if expert and row["turn"] < 5
                        else move
                    )
                    if expert:
                        samples.append(dict(row, visits=visits, q=q))
            counter["changed"] += int(pick != base)
        switch = not streaming and all(
            n is None or s["attempts"] >= limit for n, s in zip(nets, stats)
        )
        child = host.ask("finish" if switch else "play", pick)
        if not streaming and not switch and "error" in child and pick != base:
            child = host.ask("play", base)
            counter["fallback"] += 1
        streaming |= switch
        row = child
    return dict(
        seed=seed,
        seat=candidate,
        winner=row.get("winner"),
        error=row.get("error"),
        end=row,
        rows=samples,
        stats=[dict(c) for c in stats],
        streamed=streaming,
    )


def generate(count, workers, simulations):
    net = Inference("v124.pt")
    folder = Path(f"experts{simulations}")
    folder.mkdir(exist_ok=True)
    panel = draws()

    def task(i):
        start = time.monotonic()
        f = folder / f"{i:04}.json.gz"
        if f.exists():
            return
        pair = panel[i % len(panel)]
        host = Host("train.json", pair, "115", "serve125")
        try:
            g = duel(host, [net, net], 125200000 + 101 * i, 2, 6, True, simulations)
        finally:
            host.close()
        g["pair"] = pair
        with gzip.open(f.with_suffix(".tmp"), "wt") as out:
            json.dump([g], out, separators=(",", ":"))
        f.with_suffix(".tmp").replace(f)
        print(
            i,
            len(g["rows"]),
            sum(s.get("visits", 0) for s in g["stats"]),
            round(time.monotonic() - start, 2),
            str(g["error"])[:100],
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(task, range(count)))


def evaluate(ckpt, count, workers):
    name = Path(ckpt).stem
    net = Inference(ckpt)
    old = Inference("v124.pt")

    def task(job):
        (i, group, fmt, file, pair, _), rival = job
        folder = Path(name + "-vs-" + rival)
        folder.mkdir(exist_ok=True)
        out = folder / f"{i:03}.json"
        if out.exists():
            return
        seed = 125800000 + 101 * i
        h = Host(
            file,
            pair,
            "115",
            "serve-policy-full125" if rival == "115" else "mixed-policy-full125",
        )
        games = []
        try:
            for seat in (0, 1):
                nets = [old if rival == "124" else None] * 2
                nets[seat] = net
                g = duel(h, nets, seed, seat, 3)
                g.update(
                    file=file,
                    pair=pair,
                    group=group,
                    format=fmt,
                    rival=rival,
                    model=name,
                )
                games.append(g)
                if g["error"] == "prompt cap" and seat == 0:
                    h.close()
                    h = Host(
                        file,
                        pair,
                        "115",
                        (
                            "serve-policy-full125"
                            if rival == "115"
                            else "mixed-policy-full125"
                        ),
                    )
        finally:
            h.close()
        tmp = out.with_suffix(".tmp")
        tmp.write_text(json.dumps(games))
        tmp.replace(out)
        print(
            name,
            rival,
            i,
            [g["winner"] for g in games],
            [str(g["error"])[:80] for g in games],
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        list(
            pool.map(
                task, [(j, v) for j in list(jobs())[:count] for v in ("115", "124")]
            )
        )


if __name__ == "__main__":
    if sys.argv[1] == "experts":
        generate(*map(int, sys.argv[2:]))
    else:
        evaluate(sys.argv[1], *map(int, sys.argv[2:]))
