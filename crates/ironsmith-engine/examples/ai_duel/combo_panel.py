"""Collect and audit game-level outcomes for the frozen Legacy Show and Tell pools."""

from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse, hashlib, json, random, subprocess

SETTINGS = {
    77: "select-v1",
    78: "opener-v1",
    79: "both-v1",
    80: "mana-v1",
    81: "line-v1",
}
FILES = {76: "base", 77: "s", 78: "o", 79: "b", 80: "m", 81: "l"}
DEV = [42, 15, 0]
TEST = [43, 1, 16, 44, 2, 45, 3, 46, 4, 47, 5, 48]


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def jobs(validation):
    if validation:
        for k, i in enumerate(TEST):
            for j in [34 + k % 8, 18 + k % 6, 26 + k % 7, 24]:
                yield [i, j, [781000000 + 10000 * i + 100 * j + n for n in range(6)]]
    else:
        for j in [33, 17, 25]:
            for i in DEV:
                yield [i, j, [780000000 + 10000 * i + 100 * j + n for n in range(8)]]


def check_pool(d):
    if len(d) != 49 or len({tuple(sorted(x["main"].items())) for x in d}) != len(d):
        raise ValueError("pool must contain the frozen, distinct main decks")
    used = []
    for mode in [False, True]:
        seen = set()
        for i, j, _ in jobs(mode):
            p, o = d[i], d[j]
            kind = "sneak" if i >= 42 else "omni" if i in (15, 16) else "aluren"
            card = {"sneak": "Sneak Attack", "omni": "Omniscience", "aluren": "Aluren"}[
                kind
            ]
            style = (
                "tempo"
                if j == 24
                else "control" if j < 24 else "aggro" if j >= 33 else "combo"
            )
            if (
                p["role"] != kind
                or not p["main"].get(card)
                or p["main"].get("Show and Tell", 0) < 3
                or o["role"] != "opponent"
                or o["style"] != style
                or "Show and Tell" in o["main"]
            ):
                raise ValueError("incorrect pilot or opposing strategy")
            for x in (p, o):
                if (
                    x["format"] != "legacy"
                    or x["split"] != "test"
                    or sum(x["main"].values()) != 60
                    or min(x["main"].values()) < 1
                ):
                    raise ValueError("not a full reserved Legacy main deck")
            seen.update([i, j])
        used.append(seen)
    if used[0] & used[1]:
        raise ValueError("lists reused across panels")


def check_policy(root, v):
    base = read(root / "v76.json")
    if "combo" in base or base["outcome_version"] != 76:
        raise ValueError("wrong reference")
    if v != 76 and read(root / f"v{v}.json") != dict(
        base, outcome_version=v, combo=SETTINGS[v]
    ):
        raise ValueError("checkpoint has an unrelated change")


def load_games(path, pair, seeds, arms):
    rows = list(map(json.loads, path.read_text().splitlines()))
    expected = [(seed, version) for seed in seeds for version in arms]
    if len(rows) != len(expected):
        raise ValueError(f"{path}: missing or extra result")
    result = {v: [] for v in arms}
    for g, (s, v) in zip(rows, expected, strict=True):
        seat = 2 if v == 76 else s % 2
        if (
            (g["pair"], g["seed"], g["seat"], g["probe"]) != (pair, s, seat, 0)
            or g["error"] is not None
            or type(g["winner"]) != int
            or g["winner"] not in (0, 1)
        ):
            raise ValueError(
                f"{path}: wrong match, missing winner or engine error at {s}"
            )
        for p, events in enumerate(g["events"]):
            for k in events:
                if k.startswith("combo_") and (
                    p != seat
                    or (
                        k in ("combo_petal", "combo_sneak", "combo_land")
                        and v not in (80, 81)
                    )
                    or (
                        k
                        in (
                            "combo_ponder",
                            "combo_return",
                            "combo_dig",
                            "combo_shuffle",
                        )
                        and v not in (77, 79, 81)
                    )
                ):
                    raise ValueError(f"{path}: intervention in wrong arm")
        result[v].append(g)
    return result


def score(a, b, v):
    p = a["seed"] % 2
    if a["pair"] != b["pair"] or a["seed"] != b["seed"]:
        raise ValueError("unpaired game")
    for seat in range(2):
        if (seat != p or v not in (78, 79)) and a["events"][seat].get("mulligans") != b[
            "events"
        ][seat].get("mulligans"):
            raise ValueError("unexpected opening change")
    old, new = a["winner"] == p, b["winner"] == p
    return Counter(
        deals=1,
        old=old,
        new=new,
        gain=new and not old,
        loss=old and not new,
        mulligan_changed=a["events"][p].get("mulligans")
        != b["events"][p].get("mulligans"),
        guards_old=a["cycle_breaks"] > 0,
        guards_new=b["cycle_breaks"] > 0,
        declined_old=a["discarded_plans"],
        declined_new=b["discarded_plans"],
        rejected_old=a["payments"][0],
        rejected_new=b["payments"][0],
    )


def interval(per_list):
    # Resample the pilot list, keeping both seats and all opposing lists together.
    rng = random.Random(780124)
    n = len(per_list)
    means = sorted(sum(rng.choices(per_list, k=n)) / n for _ in range(10000))
    return [means[249], means[9749]]


def summarize(root, validation, version):
    d = read(root / "db.json")["decks"]
    check_pool(d)
    check_policy(root, version)
    groups = defaultdict(Counter)
    if validation:
        if version not in (79, 81):
            raise ValueError("only locked candidates have a validation panel")
        hashes = []
        for folder, ver in [("validation", 81), ("alt", 79)]:
            check_policy(root, ver)
            meta = read(root / folder / "manifest.json")
            if meta["rows"] != list(jobs(True)) or meta["hashes"][1:] != [
                digest(root / name) for name in ["db.json", "v76.json", f"v{ver}.json"]
            ]:
                raise ValueError("manifest mismatch")
            if {f.name for f in (root / folder).glob("*.jsonl")} != {
                f"{i}-{j}.jsonl" for i, j, _ in jobs(True)
            }:
                raise ValueError("unexpected or missing validation batch")
            hashes.append(meta["hashes"][0])
        if len(set(hashes)) != 1:
            raise ValueError("validation workers differ")
    for i, j, seeds in jobs(validation):
        file = f"{i}-{j}.jsonl"
        if validation:
            g = load_games(root / "validation" / file, [i, j], seeds, [76, 81])
            if version == 79:
                g.update(load_games(root / "alt" / file, [i, j], seeds, [79]))
        else:
            g = {}
            for v in (76, version):
                g.update(load_games(root / f"{FILES[v]}-{file}", [i, j], seeds, [v]))
        for old, new in zip(g[76], g[version], strict=True):
            c = score(old, new, version)
            for key in [
                "all",
                f"list/{i}",
                f'pilot/{d[i]["role"]}',
                f'vs/{d[j]["style"]}',
                f'seat/{old["seed"]%2}',
            ]:
                groups[key].update(c)
    values = [
        (x["new"] - x["old"]) / x["deals"]
        for key, x in groups.items()
        if key.startswith("list/")
    ]
    out = dict(
        groups=dict(groups),
        better=sum(x > 0 for x in values),
        tied=values.count(0),
        worse=sum(x < 0 for x in values),
    )
    if validation:
        out["interval"] = interval(values)
    return out


def run(root, dest, binary, versions, workers):
    check_pool(read(root / "db.json")["decks"])
    for v in versions:
        check_policy(root, v)
    dest.mkdir()
    manifest = dict(
        rows=list(jobs(True)),
        hashes=[
            digest(f)
            for f in [
                binary,
                root / "db.json",
                root / "v76.json",
                root / f"v{versions[-1]}.json",
            ]
        ],
    )
    (dest / "manifest.json").write_text(json.dumps(manifest))

    def play(task):
        i, j, seeds = task
        argv = [
            binary.resolve(),
            "tournament",
            root / "db.json",
            str(i),
            str(j),
            root / "v76.json",
            root / f"v{versions[-1]}.json",
        ]
        req = "".join(
            json.dumps([seed, 2 if v == 76 else seed % 2, 0]) + "\n"
            for seed in seeds
            for v in versions
        )
        path = dest / f"{i}-{j}.jsonl"
        with path.open("x") as f, path.with_suffix(".log").open("x") as err:
            subprocess.run(
                argv,
                input=req,
                text=True,
                stdout=f,
                stderr=err,
                timeout=1500,
                check=True,
            )
        load_games(path, [i, j], seeds, versions)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(play, jobs(True)))


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("root", type=Path)
    cli.add_argument("--play", type=Path)
    cli.add_argument("--workers", type=int, default=3)
    opt = cli.parse_args()
    if opt.play:
        for folder, versions in [("validation", [76, 81]), ("alt", [79])]:
            run(opt.root, opt.root / folder, opt.play, versions, opt.workers)
    print(
        json.dumps(
            {v: summarize(opt.root, True, v) for v in [81, 79]},
            indent=2,
            sort_keys=True,
        )
    )
