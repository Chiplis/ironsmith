"""Follow up promising training decisions on an independent salt stream."""

from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import argparse
from jepa_worlds import compare, read, save, measure, check_root, MODE, Host
from jepa_advantage import describe
from jepa_features import digest, unpack, STACK, BATTLE
from evaluate import decks


def recheck(source, root, ids, count=32, horizon=16):
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    out = root / "followup"
    out.mkdir(exist_ok=True)

    def one(index):
        p = root / "train" / f"{index:04}.json.gz"
        d = read(p)
        if measure(d["attempts"])["net"] < 2:
            raise ValueError("weak initial result")
        cfg = json.loads((source / "settings.json").read_text())
        deal = read(source / f"{(d['seed']-cfg['seed'])//101:04}.json.gz")
        r = next(r for r in deal["rows"] if r["i"] == d["i"])
        actor = root / "actor-world"
        settings = dict(
            source=digest(p),
            actor=digest(actor),
            count=count,
            horizon=horizon,
            stream=1,
        )
        file = out / p.name
        if file.exists():
            if read(file)["settings"] != settings:
                raise ValueError("different followup")
            return
        h = Host("train.json", d["pair"], "115", MODE, actor=actor)
        try:
            rootrow = h.ask("seek", d["seed"], 2, d["i"])
            check_root(r, rootrow)
            attempts = compare(
                h, rootrow, r["alt"], count=count, horizon=horizon, stream=1
            )
        finally:
            h.close()
        if {a["salt"] for a in d["attempts"]} & {a["salt"] for a in attempts}:
            raise ValueError("reused sample")
        view = unpack([bytes.fromhex(r["x"])])
        board = [
            dict(
                zone="stack" if cat[0] == STACK else "battlefield",
                controller="self" if cat[2] == 1 else "opponent",
                card=names[card],
                ability=bool(nums[85]),
            )
            for k, cat, card, nums in zip(
                *(view[key][0] for key in ("kind", "cats", "card", "nums")), strict=True
            )
            if k == 3 and cat[0] in (STACK, BATTLE)
        ]
        result = dict(
            settings=settings,
            seed=d["seed"],
            prompt=d["i"],
            turn=r["turn"],
            actor=r["actor"],
            board=board,
            decks=[decks("train.json")[i]["name"] for i in d["pair"]],
            teacher=describe(r, r["base"], names),
            alternative=describe(r, r["alt"], names),
            attempts=attempts,
            stats=measure(attempts),
        )
        save(file, result)
        print(
            index, result["teacher"], result["alternative"], result["stats"], flush=True
        )

    with ThreadPoolExecutor(2) as pool:
        list(pool.map(one, ids))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("root", type=Path)
    p.add_argument("ids", type=int, nargs="+")
    recheck(**vars(p.parse_args()))
