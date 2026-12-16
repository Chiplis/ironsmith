"""Verify frozen v123 results. All candidate comparisons use matched deals."""

from pathlib import Path
import csv
import json
import academy_bench as bench

RIVALS = ("115", "121b", "122")
POLICIES = (*RIVALS, "123")
PANELS = {
    "timing": (123600000, 1600),
    "mana": (123800000, 800),
    "prowess": (123700000, 1200),
}


def lines(path):
    return list(map(json.loads, path.read_text().splitlines()))


def sample(root, panel, v):
    first, n = PANELS[panel]
    tag = {"timing": "test", "mana": "mana", "prowess": "prowess"}[panel]
    if v in ("first", "two"):
        tag = "" if panel == "timing" else tag
    rows = lines(root / f"{tag}{v}.jsonl")
    if [r["seed"] for r in rows] != list(range(first, first + n)):
        raise ValueError("incomplete panel or different seeds")
    result = []
    for r in rows:
        if panel == "prowess":
            row = r["base"]
        else:
            if (
                len(r["lines"]) != 1
                or r["lines"][0]["branch"] is not None
                or r["lines"][0]["decisions"]
            ):
                raise ValueError("probe enabled during evaluation")
            row = r["lines"][0]
            changes = sum(row["changes"][:3])
            if changes > {"first": 1, "two": 2}.get(v, 10**6):
                raise ValueError("sequence restriction was violated")
        if row["win"] not in (0, 0.5, 1):
            raise ValueError("missing result")
        result.append(row)
    return result


def summarize(rows, ref, panel):
    diffs = [r["win"] - b["win"] for r, b in zip(rows, ref, strict=True)]
    result = dict(
        games=len(rows),
        wins=sum(r["win"] == 1 for r in rows),
        draws=sum(r["win"] == 0.5 for r in rows),
        gained=sum(t > 0 for t in diffs),
        lost=sum(t < 0 for t in diffs),
    )
    if panel != "prowess":
        result.update(
            dict(
                zip(
                    ["delay", "respond", "reserve", "follow", "kept"],
                    map(sum, zip(*(r["changes"] for r in rows), strict=True)),
                    strict=True,
                )
            )
        )
        result["changed_games"] = sum(any(r["changes"][:3]) for r in rows)
    return result


def replay(root, panel, data):
    """Reconstruct each restricted rollout from the four separately played branches."""
    import torch
    from train_defense import validate

    torch.set_num_threads(1)
    h = bench.read(root / "v123.json")["defense"]
    weight = torch.tensor(h["input"])
    bias = torch.tensor(h["bias"])
    output = torch.tensor(h["output"])

    def flip(d, mask_history=False):
        x = torch.tensor(d["x"], dtype=torch.float)
        if mask_history:
            # Mask only the five history features. Keep the observed board
            # and the actual first action identical in the two rollouts.
            x[55:60] = 0
        return int(
            float(torch.relu(weight @ x + bias) @ output) > h["margins"][d["kind"]]
        )

    rows = [
        r
        for n in ([0, 1] if panel == "timing" else [2])
        for r in lines(root / f"probe{n}.jsonl")
    ]
    first, n = PANELS[panel]
    if [r["seed"] for r in rows] != list(range(first, first + n)):
        raise ValueError("unmatched counterfactuals")
    stats = dict(
        deals=n,
        menus=0,
        consequential=0,
        recoverable=0,
        both_required=0,
        both_found=0,
        masked_changes=0,
        history_gains=0,
        history_losses=0,
        examples=[],
        recovered=0,
        regressed=0,
        branches=0,
    )
    for i, row in enumerate(rows):
        paths = row["lines"]
        validate(paths)
        stats["branches"] += len(paths)
        w = [p["win"] for p in paths]
        b = c = 0
        if len(paths) == 4:
            stats["menus"] += 1
            stats["consequential"] += int(min(w) != max(w))
            stats["recoverable"] += int(max(w) > w[0])
            b = flip(paths[0]["decisions"][0])
            follow = paths[b]["decisions"]
            c = b + 2 * flip(follow[1]) if len(follow) == 2 else b
            masked = b + 2 * flip(follow[1], True) if len(follow) == 2 else b
            stats["masked_changes"] += int(masked != c)
            stats["history_gains"] += int(w[c] > w[masked])
            stats["history_losses"] += int(w[c] < w[masked])
            if w[c] > w[b] and len(stats["examples"]) < 3:
                stats["examples"].append(
                    dict(
                        seed=row["seed"],
                        outcomes=w,
                        branch=c,
                        turns=[d["turn"] for d in paths[c]["decisions"]],
                        kinds=[d["kind"] for d in paths[c]["decisions"]],
                    )
                )
            if w[3] > max(w[:3]):
                stats["both_required"] += 1
                stats["both_found"] += int(c == 3)
            stats["recovered"] += int(w[c] > w[0])
            stats["regressed"] += int(w[c] < w[0])
        for v, index in (("115", 0), ("first", b), ("two", c)):
            if any(paths[index][k] != data[v][i][k] for k in ("turn", "win")):
                raise ValueError(f"branch mismatch {panel} {v} {row['seed']}")
    return stats


def comparison(root):
    out = {}
    for panel in PANELS:
        versions = POLICIES if panel == "prowess" else (*POLICIES, "first", "two")
        data = {v: sample(root, panel, v) for v in versions}
        out[panel] = dict(
            against_115={v: summarize(data[v], data["115"], panel) for v in versions},
            v123_against={
                v: summarize(data["123"], data[v], panel)
                for v in versions
                if v != "123"
            },
        )
        if panel != "prowess":
            out[panel]["replay"] = replay(root, panel, data)
            out[panel]["two_against_first"] = summarize(
                data["two"], data["first"], panel
            )
    return out


def league(root):
    schedule = bench.read(root / "schedule.json")
    results = {}
    allrows = []
    hashes = set()
    for v in RIVALS:
        groups = {}
        for part, jobs in schedule.items():
            folder = part + v
            manifest = bench.read(root / folder / "manifest.json")
            if (
                manifest["jobs"] != jobs
                or manifest["rival"] != f"v{v}.json"
                or manifest["model"] != "v123.json"
            ):
                raise ValueError("mismatched league")
            hashes.add(manifest["hashes"]["duel2"])
            events = {
                (seed, row["seat"]): row["events"][row["seat"]]
                for _, _, seed in jobs
                for row in lines(root / folder / f"{seed}.jsonl")
            }
            rows = list(bench.collect(root, [folder]))
            for row in rows:
                e = events[row["seed"], row["seat"]]
                change = {
                    k: e.get("def_" + k, 0) for k in ("wait", "respond", "reserve")
                }
                row.pop("waited")
                row.update(
                    rival="v" + v,
                    changed=sum(change.values()),
                    follow=e.get("def_follow", 0),
                    retained=e.get("def_keep", 0),
                    **change,
                )
            groups[part] = rows
        groups["total"] = [r for group in groups.values() for r in group]
        allrows.extend(groups["total"])
        results[v] = {}
        for part, rows in groups.items():
            stats = bench.paired([dict(r, waited=0) for r in rows])
            stats.update(
                {
                    key: sum(r[key] for r in rows)
                    for key in ("wait", "respond", "reserve", "follow", "retained")
                }
            )
            results[v][part] = stats
    if len(hashes) != 1:
        raise ValueError("mixed binaries")
    with (root / "games.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=allrows[0])
        w.writeheader()
        w.writerows(allrows)
    return results


if __name__ == "__main__":
    root = Path.cwd()
    results = dict(
        training=bench.read(root / "fit.json"),
        panels=comparison(root),
        league=league(root),
    )
    (root / "results.json").write_text(json.dumps(results, indent=2) + "\n")
