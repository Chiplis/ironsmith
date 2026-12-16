"""Blind pair-ranking pilot on independent training-only v115 interventions."""

import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import secrets

from jepa_active_verify import run
from jepa_advantage import describe
from jepa_deltas import jobs, check_game
from jepa_features import unpack, digest
from jepa_worlds import read, manifest

PHASES = "untap upkeep draw main1 begin-combat attack block damage end-combat main2 end cleanup".split()


def render(row, raw, options, names):
    if any(k in row for k in ("truth", "seed", "winner", "end")):
        raise ValueError("private information")
    d = {k: v[0] for k, v in unpack([raw]).items()}
    nums, cats = d["nums"], d["cats"]
    players = sorted(nums[1:3], key=lambda x: -x[18])
    fields = [
        f"turn {row['turn']} {PHASES[int(cats[0,3])-1]} {'own' if players[0][19] else 'opponent'}"
    ]
    for title, p in zip(("me", "opp"), players):
        mana = "".join(ch * int(round(v * 8)) for ch, v in zip("WUBRGC", p[6:12]))
        fields.append(
            f"{title} life {round(p[0]*16)} hand {round(p[12]*8)} land plays used {round(p[4])} mana {mana or '-'}"
        )
    groups = defaultdict(list)
    for i, k in enumerate(d["kind"]):
        if k != 3 or cats[i, 0] not in (2, 3, 4, 6, 8):
            continue
        zone = {2: "hand", 3: "grave", 4: "exiled", 6: "board", 8: "stack"}[cats[i, 0]]
        owner = cats[i, 2] if zone in ("board", "stack") else cats[i, 1]
        if zone == "hand" and owner != 1:
            continue
        v = nums[i]
        name = names[d["card"][i]]
        if zone == "board":
            if v[2]:
                name += f" {round(v[0]*8)}/{round(v[1]*8)}"
            name += "".join(
                " " + s
                for j, s in [
                    (76, "tapped"),
                    (77, "sick"),
                    (80, "attacking"),
                    (81, "blocked"),
                    (82, "blocking"),
                ]
                if v[j]
            )
            if v[69]:
                name += f" damage={round(v[69]*8)}"
        groups[("my " if owner == 1 else "opp ") + zone].append(name)
    fields.extend(k + " " + ", ".join(v) for k, v in groups.items())
    fields.append("A = " + options[0] + " | B = " + options[1])
    return " / ".join(fields)


def prepare(root, out, count):
    if (out / "key.json").exists():
        raise ValueError("already blinded")
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    pool = defaultdict(list)
    files = {}
    for i, job in enumerate(jobs(0)[:192]):
        if i < 152 or job["fold"] != 0:
            continue
        path = root / "card-games-0" / f"{i:04}.json.gz"
        files[path.name] = digest(path)
        for g, seed in zip(read(path), job["seeds"], strict=True):
            check_game(g, job, seed)
            for j, b in enumerate(g["branches"]):
                if "winner" not in b["end"] or not b["rows"]:
                    continue
                r = b["rows"][0]
                if r["ask"] != "Priority" or not (
                    set(b["actions"]) & {"cast", "activate"}
                ):
                    continue
                options = [
                    describe(r, m, names).strip() for m in (r["base"], b["other"])
                ]
                if options[0] == options[1] or any("unknown" in m for m in options):
                    continue
                raw = bytes.fromhex(r["x"])
                index = sum(q["turn"] < r["turn"] for q in g["rows"]) + b["index"]
                if g["rows"][index] != r:
                    raise ValueError("wrong root ordinal")
                pool[seed].append((i, job, j, g, b, r, options, index, raw))

    def priority(key):
        return hashlib.sha256(f"blind-01:{key}".encode()).digest()

    if len(pool) < count:
        raise ValueError(f"only {len(pool)} eligible games")
    keys = []
    prompts = []
    for n, seed in enumerate(sorted(pool, key=priority)[:count], 1):
        i, job, j, g, b, r, options, index, raw = min(
            pool[seed], key=lambda z: priority((seed, z[2]))
        )
        flip = secrets.randbits(1)
        if flip:
            options.reverse()
        prompts.append(str(n) + ". " + render(r, raw, options, names))
        keys.append(dict(group=i, branch=j, seed=seed, flip=flip, index=index))
    manifest(
        out,
        dict(
            files=files,
            actor=digest(root / "actor-stages"),
            count=count,
            code=digest(__file__),
            inputs={
                k: digest(k)
                for k in ("v115.json", "names.json", "texts.json", "train.json")
            },
        ),
    )
    (out / "key.json").write_text(json.dumps(keys))
    (out / "questions.txt").write_text("\n".join(prompts) + "\n")
    (out / "commitment.json").write_text(
        json.dumps(
            {k: digest(out / k) for k in ("key.json", "questions.txt", "settings.json")}
        )
    )
    print(len(prompts), "blinded pairs from", len(pool), "eligible games", flush=True)


def finish(root, out, answer):
    cfg = json.loads((out / "settings.json").read_text())
    if (
        any(
            digest(out / k) != v
            for k, v in json.loads((out / "commitment.json").read_text()).items()
        )
        or any(digest(k) != v for k, v in cfg["inputs"].items())
        or digest(__file__) != cfg["code"]
        or digest(root / "actor-stages") != cfg["actor"]
    ):
        raise ValueError("changed blind trial")
    if len(answer) != cfg["count"] or set(answer) - set("AB"):
        raise ValueError("one A/B choice per question required")
    manifest(
        out / "locked", dict(commitment=digest(out / "commitment.json"), answer=answer)
    )
    keys = json.loads((out / "key.json").read_text())
    scores = Counter()
    records = []
    for n, (k, pick) in enumerate(zip(keys, answer, strict=True), 1):
        i = k["group"]
        path = root / "card-games-0" / f"{i:04}.json.gz"
        if digest(path) != cfg["files"][path.name]:
            raise ValueError("changed archive")
        g = next(g for g in read(path) if g["seed"] == k["seed"])
        b = g["branches"][k["branch"]]
        r = dict(b["rows"][0], index=k["index"])
        seat = r["actor"]
        changed = (pick == "B") != bool(k["flip"])
        actual = [int(h["end"]["winner"] == seat) for h in (g, b)]
        scores["different"] += int(changed)
        scores["teacher_wins"] += actual[0]
        scores["judge_wins"] += actual[changed]
        scores["decisive"] += int(actual[0] != actual[1])
        scores["rescued"] += int(actual[changed] > actual[0])
        scores["harmed"] += int(actual[changed] < actual[0])
        records.append(dict(question=n, changed=changed, wins=actual))
    print("original draws", scores, flush=True)
    result = dict(original=scores, records=records)
    (out / "original.json").write_text(json.dumps(result, indent=2) + "\n")
    samples = Counter()
    for n, k in enumerate(keys, 1):
        i = k["group"]
        g = next(
            g
            for g in read(root / "card-games-0" / f"{i:04}.json.gz")
            if g["seed"] == k["seed"]
        )
        b = g["branches"][k["branch"]]
        row = dict(b["rows"][0], index=k["index"])
        trial = dict(
            id=k["branch"], row=row, other=b["other"], actions=b["actions"], prob=None
        )
        r = run(
            root / "actor-stages",
            g,
            "blind",
            trial,
            bytes.fromhex(row["x"]),
            out / f"sample-{n:02}.json",
        )
        cur = records[n - 1]
        cur["sampled"] = r["counts"]
        cur["status"] = r["category"]
        samples[r["category"]] += 1
        if r["counts"].get("complete", 0) >= 3:
            delta = r["counts"]["gain"]
            samples["pairs"] += r["counts"]["complete"]
            samples["net"] += delta * int(cur["changed"])
            samples["different"] += int(cur["changed"])
            samples["decisive"] += int(delta != 0)
            samples["judge_correct"] += int(
                delta != 0 and (delta > 0) == cur["changed"]
            )
            samples["teacher_correct"] += int(delta < 0)
        print(n, cur["status"], flush=True)
    result["fresh"] = samples
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(samples)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=16)
    p.add_argument("--answer")
    args = p.parse_args()
    if args.answer:
        finish(args.root, args.out, args.answer)
    else:
        prepare(args.root, args.out, args.count)
