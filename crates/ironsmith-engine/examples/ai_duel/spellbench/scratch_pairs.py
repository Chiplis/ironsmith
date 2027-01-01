"""Native paired self-play. Change a single combat decision, then play to termination."""

from collections import defaultdict, Counter
from pathlib import Path
from functools import partial
import argparse, json, gzip, os, shutil, hashlib, random
import torch
from scratch import Arena, play, actor, read, atomic, digest, schedule


def category(obs):
    acts = [f.index(1) for _, f in obs["actions"]]
    if acts not in ([16, 15], [18, 17]):
        return None
    if 17 in acts:
        return "block"
    foes = [f for z, _, f, *_ in obs["cards"] if z == 2 and f[1] and f[9] and not f[8]]
    return "contested" if foes else "open"


def fingerprint(row):
    h = hashlib.sha256()
    h.update(row[0].tobytes())
    h.update(row[1].tobytes())
    h.update(str(row[2:]).encode())
    return h.hexdigest()


class Replay(Arena):
    def __init__(self, *args, plans=None, casts=False):
        self.casts = casts
        super().__init__(*args)
        self.plans = plans or {}
        self.options = defaultdict(list)
        self.switched = set()

    def predict(self, requests):
        active = []
        for req in requests:
            conn, hist, key, s, (obs, row) = req
            i = len(self.samples[key])
            if key in self.plans and key not in self.switched:
                prefix, at, expected, alternate = self.plans[key]
                seat, k, _ = prefix[i]
                assert s == seat
                ids, x, _, start, n = row
                if i == at:
                    assert fingerprint(row) == expected and k != alternate
                    k = alternate
                    self.switched.add(key)
                assert 0 <= k < n
                hist[s].append((ids[start + k, 1], x[start + k].copy()))
                self.samples[key].append((s, k, None))
                conn.sendall(bytes([k]))
            else:
                if self.casts == "priority" and not self.plans:
                    passing = next((j for j, (_, f) in enumerate(obs["actions"]) if f[0]), None)
                    if passing is not None:
                        for j, ((obj, _), f) in enumerate(obs["actions"]):
                            if obj and (f[4] or f[5]) and not obs["cards"][obj-1][2][9]:
                                self.options[key].append((
                                    i,s,obs["cards"][obj-1][1],obs,
                                    [(int(u), v.tolist()) for u, v in hist[s][-6:]],
                                    fingerprint(row),j,passing,
                                ))
                elif self.casts == "targets" and not self.plans:
                    actions = obs["actions"]
                    if len(actions) > 1 and all(any(f[7:10]) for _, f in actions):
                        prev = hist[s][-1] if hist[s] else None
                        source = actions[0][0][1]
                        name = obs["cards"][source-1][1] if source else (
                            next((n for n, j in self.cards.items() if j == prev[0]), None)
                            if prev and (prev[1][4] or prev[1][5]) else None
                        )
                        if name:
                            self.options[key].append((
                                i, s, name, obs,
                                [(int(u), v.tolist()) for u, v in hist[s][-6:]],
                                fingerprint(row),
                            ))
                elif self.casts and not self.plans:
                    for action, ((a, _), f) in enumerate(obs["actions"]):
                        if a and (f[4] or f[5]) and obs["cards"][a - 1][2][11]:
                            kind = obs["cards"][a - 1][1]
                            self.options[key].append(
                                (
                                    i,
                                    s,
                                    kind,
                                    obs,
                                    [(int(u), v.tolist()) for u, v in hist[s][-6:]],
                                    fingerprint(row),
                                    action,
                                )
                            )
                elif not self.plans and (kind := category(obs)):
                    self.options[key].append(
                        (
                            i,
                            s,
                            kind,
                            obs,
                            [(int(a), f.tolist()) for a, f in hist[s][-6:]],
                            fingerprint(row),
                        )
                    )
                active.append(req)
        if active:
            super().predict(active)


def outcome(game, seat):
    assert not game["error"]
    return 0 if game["winner"] is None else (1 if game["winner"] == seat else -1)


def collect(source, dest, rounds, workers, base, casts=False, checkpoint=12000):
    dest.mkdir(exist_ok=True)
    ck = source / f"{checkpoint}.pt"
    net = actor(ck)
    cards = read(ck)["state"]["cards"]
    config = dict(
        parent=digest(ck), actor=digest(source / "actor"), base=base, version=1
    )
    if casts:
        config.update(casts=casts, checkpoint=checkpoint)
    if (dest / "config.json").exists():
        assert json.loads((dest / "config.json").read_text()) == config
    else:
        atomic(dest / "config.json", config)
    for r in range(rounds):
        output = dest / f"{r:04}.json.gz"
        if output.exists():
            continue
        if (dest / "PAUSE").exists():
            break
        jobs = [
            [base + 128 * r + 2 * i, p]
            for i, (_, p) in enumerate(schedule(8, base + r, 1))
        ]
        roles = {key: ["live", "live"] for key, _ in jobs}

        def run(tasks, plans=None):
            return play(
                source,
                net,
                cards,
                tasks,
                roles,
                {},
                workers,
                False,
                partial(Replay, plans=plans, casts=casts),
            )

        games, server, t = run(jobs)
        info = {g["seed"]: g for g in games}
        records = []
        errors = []
        for g in games:
            if g["error"]:
                errors.append(g)
        for stage in range(2):
            plans = {}
            selection = {}
            for key, p in jobs:
                if info[key]["error"]:
                    continue
                options = server.options[key]
                rng = random.Random(key + 7)
                buckets = defaultdict(list)
                for option in options:
                    if casts == "priority" and server.samples[key][option[0]][1] not in option[6:]:
                        continue
                    if casts is True:
                        old = server.samples[key][option[0]][1]
                        if not option[3]["actions"][old][1][0]:
                            continue
                    buckets[option[2]].append(option)
                kinds = [k for k in ["contested", "block", "open"] if buckets[k]]
                if casts:
                    kinds = list(buckets)
                    rng.shuffle(kinds)
                if not kinds:
                    continue
                if len(kinds) > 1 and key % 6 == 0:
                    rng.shuffle(kinds)
                for k in kinds:
                    rng.shuffle(buckets[k])
                order = [
                    buckets[k][j]
                    for j in range(2)
                    for k in kinds
                    if j < len(buckets[k])
                ]
                if stage >= len(order):
                    continue
                option = order[stage]
                i, s, kind, obs, hist, signature = option[:6]
                old = server.samples[key][i][1]
                if casts == "priority":
                    alternate = option[7] if old == option[6] else option[6]
                elif casts == "targets":
                    alternate = rng.choice([j for j in range(len(obs["actions"])) if j != old])
                else:
                    alternate = option[6] if casts else 1 - old
                plans[key] = (server.samples[key], i, signature, alternate)
                selection[key] = option
            tasks = [j for j in jobs if j[0] in plans]
            if not tasks:
                continue
            alternatives, alt, t2 = run(tasks, plans)
            t["collection"] += t2["collection"]
            for g in alternatives:
                key = g["seed"]
                if g["error"]:
                    errors.append(g)
                    continue
                assert key in alt.switched
                i, s, kind, obs, hist, signature = selection[key][:6]
                k = 0 if casts else server.samples[key][i][1]
                result = [0, 0]
                result[k] = outcome(info[key], s)
                result[1 - k] = outcome(g, s)
                records.append(
                    dict(
                        seed=key,
                        pair=g["pair"],
                        index=i,
                        seat=s,
                        kind=kind,
                        obs=obs,
                        hist=hist,
                        choice=k,
                        outcomes=result,
                        hash=signature,
                    )
                )
                if casts:
                    records[-1].update(
                        alternate=plans[key][3], original=server.samples[key][i][1]
                    )
        assert records
        stats = dict(
            round=r,
            baseline=len(games),
            branches=len(records),
            errors=len(errors),
            seconds=t["collection"],
            contexts=dict(Counter(z["kind"] for z in records)),
            changes=dict(
                Counter(
                    z["kind"] for z in records if z["outcomes"][0] != z["outcomes"][1]
                )
            ),
        )
        tmp = output.with_suffix(".tmp")
        with gzip.open(tmp, "wt", compresslevel=2) as f:
            json.dump(dict(stats=stats, records=records, errors=errors, games=games), f)
        os.replace(tmp, output)
        print(json.dumps(stats), flush=True)


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--rounds", type=int, default=32)
    p.add_argument("--workers", type=int, default=7)
    p.add_argument("--base", type=int, default=1300000000)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--casts", action="store_true")
    mode.add_argument("--priority", dest="casts", action="store_const", const="priority")
    mode.add_argument("--targets", dest="casts", action="store_const", const="targets")
    p.add_argument("--checkpoint", default=12000)
    args = p.parse_args()
    if args.casts and args.base == 1300000000:
        p.error("choose a separate seed family for spell comparisons")
    collect(**vars(args))
