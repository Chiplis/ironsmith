"""Broader root menus and verified alignment with the uniform training interventions."""

from pathlib import Path
import sys, json
import numpy as np
from jepa_advantage import points
from jepa_deltas import jobs, check_game, menu
from jepa_features import digest, unpack, PASS
from jepa_frontier import check, load
from jepa_long_paths import LIMIT, SPLIT
from jepa_turn import tempo_options
from jepa_windows import candidates
from jepa_worlds import manifest, read

MAX_WIDTH = 11


def options(row):
    """Use the same exclusions as the intervention collector. Preserve old slots."""
    if row.get("node", 0) or set(row) & {
        "winner",
        "end",
        "seed",
        "sampled_opponent",
        "truth",
    }:
        raise ValueError("need visible observation")
    width = menu(row)
    primary = tempo_options(row, True)
    role, extras = candidates(row)
    base = row["base"]
    remaining = []
    if width <= 32 and row["ask"] in {
        "Priority",
        "ChooseTarget",
        "DeclareAttackers",
        "DeclareBlockers",
        "ChooseCards",
        "May",
        "ChooseModes",
    }:
        used = {base, *primary, *extras}
        blocked = set()
        if row["ask"] == "Priority":
            raw = bytes.fromhex(row["x"])
            c = unpack([raw])["cats"][0, raw[3] : raw[3] + width]
            if c[base, 8] == 1:
                blocked.update(int(i) for i in np.flatnonzero(c[:, 7] == PASS))
        remaining = [i for i in range(width) if i not in used | blocked]
    all_moves = (primary + extras + remaining)[:MAX_WIDTH]
    check(
        len({base, *all_moves}) == len(all_moves) + 1
        and all(0 <= k < width for k in all_moves),
        "duplicate or invalid move",
    )
    return primary, role, extras, all_moves


def rows(g):
    for b in g["branches"]:
        if "winner" not in b["end"]:
            continue
        root = b["rows"][0]
        seat, t, other = b["seat"], b["turn"], b["other"]
        check(
            (root["actor"], root["turn"], root["base"]) == (seat, t, b["base"])
            and 0 <= other < menu(root),
            "fork changed",
        )
        primary, role, extra, broad = options(root)
        label = "resources" if other in primary else role if other in extra else "other"
        y = [points(r["end"]["winner"], seat) for r in (g, b)]
        yield g["seed"], t, seat, y, label, other in broad, len(broad), root[
            "ask"
        ], "/".join(b["actions"])


def run(a):
    old = a / "paths-38"
    dest = a / "breadth"
    long = a / "long-paths"
    report = load(long / "result.json")
    spec = load(old / "settings.json")
    check(
        len(spec["shards"]) == len(report["parts"]) == LIMIT
        and load(long / "settings.json")["paths"] == digest(old / "result.json"),
        "wrong data",
    )
    prior = a / "screen-audit"
    check(
        load(prior / "result.json")["menus"] == digest(prior / "menus.npz"),
        "wrong check menus",
    )
    manifest(
        dest,
        dict(
            program=digest(__file__),
            inputs=digest(old / "settings.json"),
            paths=digest(long / "result.json"),
            study=digest(prior / "menus.npz"),
            limit=MAX_WIDTH,
            sources={
                k: digest(Path(__file__).with_name(k))
                for k in ("jepa_turn.py", "jepa_windows.py", "jepa_deltas.py")
            },
        ),
    )
    schedule = jobs(0)
    total = []
    n = 0
    for j, h in enumerate(spec["shards"]):
        path = a / "card-data-0" / f"{j:03}.npz"
        prefix = long / path.name
        check(
            digest(path) == h and digest(prefix) == report["parts"][j]["sha"],
            "altered record",
        )
        with np.load(path, allow_pickle=False) as pack:
            sources = json.loads(str(pack["meta"]))["hashes"]
        batch = []
        for k, sha in zip(range(8 * j, 8 * j + 8), sources, strict=True):
            file = a / "card-games-0" / f"{k:04}.json.gz"
            check(digest(file) == sha, "different game")
            for g, s in zip(read(file), schedule[k]["seeds"], strict=True):
                check_game(g, schedule[k], s)
                batch.extend(rows(g))
        with np.load(prefix, allow_pickle=False) as d:
            for col, key in enumerate(["deal", "turn", "seat", "y"]):
                check(
                    np.array_equal([r[col] for r in batch], d[key]),
                    "changed order " + key,
                )
        total.extend(batch)
        if j + 1 == SPLIT:
            n = len(total)
        print(j, len(total), flush=True)
    data = {
        k: np.asarray(v)
        for k, v in zip(
            (
                "deal",
                "turn",
                "seat",
                "y",
                "kind",
                "admitted",
                "width",
                "prompt",
                "family",
            ),
            zip(*total),
            strict=True,
        )
    }
    with np.load(prior / "menus.npz", allow_pickle=False) as f:
        check(
            np.array_equal(data["kind"][n:], f["kind"]),
            "disagreement with verified menus",
        )
    np.savez_compressed(dest / "moves.npz", **data)
    output = dict(
        plan=digest(dest / "settings.json"),
        data=digest(dest / "moves.npz"),
        total=len(total),
        train=n,
        admitted=int(data["admitted"].sum()),
    )
    (dest / "result.json").write_text(json.dumps(output, indent=2) + "\n")
    print(output, flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
