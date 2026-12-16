"""Check first-turn gates and legal menu coverage against the original training records."""

from pathlib import Path
import json
import sys
import numpy as np
from jepa_features import digest
from jepa_deltas import check_game, jobs
from jepa_turn import tempo_options
from jepa_windows import candidates
from jepa_worlds import read, manifest

HERE = Path(__file__).resolve().parent


def load(p):
    return json.loads(p.read_text())


def raw(root, settings, parts):
    schedule = jobs(0)
    for j in range(24, 38):
        path = root / "paths-38" / f"{j:03}.npz"
        packed = root / "card-data-0" / path.name
        if digest(path) != parts[j]["sha"] or digest(packed) != settings["shards"][j]:
            raise ValueError("different check panel")
        with np.load(packed, allow_pickle=False) as f:
            hashes = json.loads(str(f["meta"]))["hashes"]
        rows = []
        for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
            p = root / "card-games-0" / f"{k:04}.json.gz"
            if digest(p) != h:
                raise ValueError("changed record")
            for game, seed in zip(read(p), schedule[k]["seeds"], strict=True):
                check_game(game, schedule[k], seed)
                for b in game["branches"]:
                    if "winner" not in b["end"]:
                        continue
                    t = b["turn"]
                    seat = b["seat"]
                    row = b["rows"][0]
                    if (row["turn"], row["actor"], row["base"]) != (t, seat, b["base"]):
                        raise ValueError("misaligned intervention")
                    legal = tempo_options(row, True)
                    role, extras = candidates(row)
                    if set(legal) & set(extras):
                        raise ValueError("overlap")
                    kind = (
                        "resources"
                        if b["other"] in legal
                        else role if b["other"] in extras else "other"
                    )
                    first = []
                    flags = []
                    labels = []
                    for d in (game, b):
                        end = d["end"]
                        flags.append([t + i > end["turn"] for i in range(1, 6)])
                        labels.append(
                            0.5 if end["winner"] is None else int(end["winner"] == seat)
                        )
                        first.append(
                            None
                            if flags[-1][0]
                            else next(r["x"] for r in d["turns"] if r["turn"] == t + 1)
                        )
                    same = first[0] is not None and first[0] == first[1]
                    rows.append((seed, seat, t, kind, same, labels, flags))
        with np.load(path, allow_pickle=False) as f:
            for i, key in enumerate(
                ("deal", "seat", "turn", "kind", "same", "y", "end")
            ):
                arr = np.asarray([r[i] for r in rows])
                if key not in ("kind", "same") and not np.array_equal(arr, f[key]):
                    raise ValueError(f"mismatched {key} at shard {j}")
            yield np.array([r[3] for r in rows]), np.array([r[4] for r in rows]), f[
                "x"
            ], f["end"], f["y"], f["deal"]
        print("checked", j, len(rows), flush=True)


def separate(x, t, w):
    # Rebuild the signed static score without the shared pooling code.
    raw = np.exp(np.asarray(w, dtype=float))
    early = t[:, :, -1].any(1)
    score = np.einsum("ndh,dh->n", x[:, 1] - x[:, 0], raw / raw.sum())
    score[early] = (x[early, 1, -1] - x[early, 0, -1]) @ (raw[-1] / raw[-1].sum())
    return score


def run(root, out):
    store = root / "screen-38"
    src = root / "paths-38"
    fit = root / "path-fit-38"
    report = load(store / "result.json")
    for k, f in [
        ("plan", "settings.json"),
        ("predictions", "gates.npz"),
        ("weights", "weights/settings.json"),
    ]:
        if digest(store / f) != report[k]:
            raise ValueError("changed gates")
    plan = load(store / "settings.json")
    if (
        plan["data"] != digest(src / "result.json")
        or plan["scorer"] != digest(fit / "weights/settings.json")
        or plan["forecasts"] != digest(fit / "predictions.npz")
    ):
        raise ValueError("different inputs")
    manifest(
        out,
        dict(
            report=digest(store / "result.json"),
            sources={
                n: digest(HERE / n)
                for n in (
                    "jepa_screen_audit.py",
                    "jepa_turn.py",
                    "jepa_windows.py",
                    "jepa_deltas.py",
                )
            },
            check="Reconstruct the earlier screen comparison from original moves, outcomes and turn counts. Count legal alternatives on recorded pairs alone.",
        ),
    )
    chunks = list(
        raw(root, load(src / "settings.json"), load(src / "result.json")["parts"])
    )
    kind, same, x, t, y, deal = (np.concatenate(v) for v in zip(*chunks, strict=True))
    d = y[:, 1] - y[:, 0]
    deep = separate(
        x.astype(float),
        t,
        load(fit / "weights/settings.json")["models"]["static-5"]["weights"],
    )
    with np.load(fit / "predictions.npz") as f:
        err = float(np.max(np.abs(deep - f["static-5"])))
        if err > 1e-12:
            raise ValueError("unverified scores")
    v = x[:, :, 0].astype(float)
    terminal = t[:, :, 0].any(1)
    diff = v[:, 1] - v[:, 0]
    tol = 1.0e-6
    gate = load(store / "weights/settings.json")["model"]
    z = np.column_stack(
        (
            np.ones(len(x)),
            np.arcsinh(40 * diff),
            np.abs(np.arcsinh(40 * diff)),
            np.tanh(100 * diff),
            np.log1p(50 * np.ptp(diff, axis=1)),
            np.abs(diff).max(1) <= tol,
            v[:, 0].mean(1),
            np.abs(2 * v[:, 0].mean(1) - 1),
            np.ptp(v[:, 0], 1),
            np.ptp(v[:, 1], 1),
            diff.min(1) > 0,
            diff.max(1) < 0,
        )
    )
    masks = dict(
        always=np.ones(len(x), bool),
        guide=terminal | (diff[:, 0] >= 0.016),
        tied=terminal | (np.max(np.abs(diff), axis=1) > tol),
        learned=terminal | (z @ gate["w"] >= gate["threshold"]),
    )
    if (same & masks["tied"]).any():
        raise ValueError("identical inputs gave different scores")
    cost = 2 + (~t[:, :, :4]).sum((1, 2))
    pos = deep >= 0.032
    eligible = deep >= 0.016
    with np.load(store / "gates.npz") as f:
        for k, m in masks.items():
            r = report["runs"][k]
            if (
                not np.array_equal(f[k], m)
                or int((eligible & m).sum()) != r["kept"]
                or int(np.where(m, cost, 2).sum()) != r["boundaries"]
                or sum(d[pos & m]) != r["net"]
            ):
                raise ValueError(f"inconsistent gate {k}")
    masks["byte_equal"] = ~same
    np.savez(out / "menus.npz", kind=kind, same=same)
    groups = {}
    for k in ("all", "resources", "extra", "land", "pass", "cast", "other"):
        sel = (
            np.ones(len(x), bool)
            if k == "all"
            else np.isin(kind, ["land", "pass", "cast"]) if k == "extra" else kind == k
        )
        rows = {}
        for name, kept in masks.items():
            yes = pos & kept & sel
            rows[name] = dict(
                kept=int((eligible & kept & sel).sum()),
                stopped=int((~kept & sel).sum()),
                saved=int((cost[~kept & sel] - 2).sum()),
                rescues=int((yes & (d == 1)).sum()),
                harms=int((yes & (d == -1)).sum()),
                rescued_deals=len(np.unique(deal[yes & (d == 1)])),
            )
        groups[k] = dict(
            n=int(sel.sum()),
            boundaries=int(cost[sel].sum()),
            eligible=int((eligible & sel).sum()),
            outcomes=rows,
        )
        print(
            k,
            groups[k]["n"],
            [
                (
                    name,
                    r["rescues"],
                    r["harms"],
                    round(r["saved"] / groups[k]["boundaries"], 3),
                )
                for name, r in rows.items()
            ],
            flush=True,
        )
    result = dict(
        groups=groups,
        settings=digest(out / "settings.json"),
        menus=digest(out / "menus.npz"),
        max_difference=err,
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    run(*map(Path, sys.argv[1:]))
