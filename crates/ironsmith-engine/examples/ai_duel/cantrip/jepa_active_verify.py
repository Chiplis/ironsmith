"""Recheck every observed rescue on fresh paired hidden worlds in both arms."""

import argparse
from collections import Counter
from concurrent.futures import ProcessPoolExecutor, as_completed
import json
import random
from pathlib import Path
import signal
import time

from jepa_active import cpu, read, schedule, validate
from jepa_endings import scores
from jepa_features import digest
from jepa_worlds import MODE, Host, UNSAMPLEABLE, check_root, fingerprint, manifest

WORLDS, ATTEMPTS, HORIZON = 5, 10, 32


def rescue(g, r):
    s = r["row"]["actor"]
    return g["end"]["winner"] != s and r.get("end", {}).get("winner") == s


def classify(samples, seat):
    stats = Counter()
    for x in samples:
        if "error" in x:
            stats["unavailable"] += 1
            continue
        a, b = scores([e["winner"] for e in x["pair"]], seat)
        stats["complete"] += 1
        stats["gain"] += b - a
        stats["rescues" if b > a else "harms" if a > b else "ties"] += 1
    result = "insufficient"
    if stats["complete"] >= 3:
        result = (
            "supported"
            if stats["gain"] >= 2
            else "reversed" if stats["gain"] < 0 else "inconclusive"
        )
    return result, stats


def sample(h, seed, r, raw, segmented=False):
    stored = r["row"]
    if segmented:
        # Reconstruct the same checkpoints available to the playing policy
        # after each resolution. The root must still match exactly.
        from jepa_match import Watch

        h = Watch(h, segments=True)
        row = h.ask("start", seed, 2)
        for _ in range(stored["index"]):
            if "x" not in row:
                raise ValueError("teacher ended before decision")
            row = h.ask("play", row["base"])
        h.pause()
    else:
        row = h.ask("seek", seed, 2, stored["index"])
    if "error" in row:
        return [dict(error=row["error"])]
    check_root(dict(stored, x=raw.hex()), row)
    if not 0 <= r["other"] < raw[4] or r["other"] == row["base"]:
        raise ValueError("not an alternative")
    rng = random.Random("impact-verify-v1:" + fingerprint(row))
    samples = []
    complete = 0
    for _ in range(ATTEMPTS):
        salt = rng.getrandbits(56)
        pair = h.ask("endings", salt, [row["base"], r["other"]], HORIZON, {})
        if isinstance(pair, dict):
            samples.append(dict(salt=salt, error=pair["error"]))
            if pair["error"] in UNSAMPLEABLE or pair["error"] == "long priority window":
                break
            continue
        if len(pair) != 2 or any("winner" not in e for e in pair):
            raise ValueError("unfinished pair")
        samples.append(dict(salt=salt, pair=pair))
        complete += 1
        if complete == WORLDS:
            break
    return samples


def expire(*args):
    raise TimeoutError("sample time limit")


def run(actor, job, arm, r, raw, path, segmented=False):
    ident = dict(
        seed=job["seed"],
        pair=job["pair"],
        arm=arm,
        id=r["id"],
        seat=r["row"]["actor"],
        actions=r["actions"],
        prob=r["prob"],
    )
    if not path.exists():
        before, c = time.monotonic(), cpu()
        host = Host("train.json", job["pair"], "115", MODE, actor=actor)
        timeout = False
        prior = signal.signal(signal.SIGALRM, expire)
        try:
            signal.alarm(600)
            samples = sample(host, job["seed"], r, raw, segmented)
        except TimeoutError:
            timeout = True
            host.proc.kill()
            samples = [dict(error="sample time limit")]
        finally:
            signal.alarm(0)
            signal.signal(signal.SIGALRM, prior)
            if timeout:
                host.proc.stdin.close()
                host.proc.stdout.close()
                host.proc.wait()
            else:
                host.close()
        category, counts = classify(samples, ident["seat"])
        record = dict(
            **ident,
            samples=samples,
            category=category,
            counts=counts,
            seconds=time.monotonic() - before,
            cpu=cpu() - c,
        )
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(record, indent=2) + "\n")
        tmp.replace(path)
    record = json.loads(path.read_text())
    if any(record[k] != v for k, v in ident.items()) or classify(
        record["samples"], record["seat"]
    ) != (record["category"], record["counts"]):
        raise ValueError("mismatched verification")
    return record


def verify(root, folder, out, workers=2, segmented=False):
    cfg = json.loads((folder / "settings.json").read_text())
    data = json.loads((folder / "result.json").read_text())
    plan = cfg["plan"]
    actor = root / cfg.get("actor_name", "actor-stages")
    if (
        digest(folder / "settings.json") != data["settings"]
        or digest(actor) != cfg["actor"]
        or plan != schedule((plan[0]["seed"] - 240000000) // 101, len(plan))
        or any(digest(k) != v for k, v in cfg["files"].items())
    ):
        raise ValueError("changed sample")
    manifest(
        out,
        dict(
            source=digest(folder / "result.json"),
            actor=cfg["actor"],
            code=digest(__file__),
            worlds=WORLDS,
            attempts=ATTEMPTS,
            horizon=HORIZON,
            segmented=segmented,
            criterion="at least 3 pairs and net 2 wins",
        ),
    )
    tasks = []
    for i, job in enumerate(plan):
        for u, arm in enumerate(("active", "uniform")):
            path = folder / f"{i:05}-{u}.npz"
            if digest(path) != data["files"][path.name]:
                raise ValueError("changed decision")
            g, raw = read(path)
            validate(g)
            if (
                g["seed"] != job["seed"]
                or g["pair"] != job["pair"]
                or g["uniform"] != bool(u)
            ):
                raise ValueError("wrong verification input")
            for r in g.get("trials", []):
                if rescue(g, r):
                    tasks.append(
                        (
                            actor,
                            job,
                            arm,
                            r,
                            raw[r["row"]["x"]],
                            out / f"{path.stem}-{r['id']}.json",
                        )
                    )
    print(len(tasks), "rescues", flush=True)
    results = {arm: Counter() for arm in ("active", "uniform")}
    with ProcessPoolExecutor(workers) as pool:
        for i, future in enumerate(
            as_completed([pool.submit(run, *t, segmented) for t in tasks]), 1
        ):
            r = future.result()
            row = results[r["arm"]]
            row["checked"] += 1
            row["cpu"] += r["cpu"]
            row[r["category"]] += 1
            row.update(r["counts"])
            print(i, len(tasks), r["arm"], r["category"], dict(r["counts"]), flush=True)
    for arm, row in results.items():
        if row["checked"] != data[arm]["counts"].get("rescues", 0):
            raise ValueError("missing rescues")
        row["total_cpu"] = row["cpu"] + data[arm]["counts"]["cpu"]
        row["supported_per_cpu_hour"] = 3600 * row["supported"] / row["total_cpu"]
    result = dict(
        settings=digest(out / "settings.json"),
        files={p.name: digest(p) for *_, p in tasks},
        **results,
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(results, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for k in ("root", "folder", "out"):
        p.add_argument(k, type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--segmented", action="store_true")
    verify(**vars(p.parse_args()))
