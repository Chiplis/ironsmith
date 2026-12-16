"""Frozen, paired development trial for rolling mana allocation against v115."""

from collections import Counter
import json, sys
from pathlib import Path
import numpy as np
from jepa_commitment import decide, PLANS, LIMIT
from jepa_campaign import settings
from jepa_worlds import manifest, save, Host, MODE, fingerprint, check_root
from jepa_frontier import check, digest, load
from jepa_wide_duels import cpu
from jepa_report import interval

HERE = Path(__file__).resolve().parent


def vote(r, s, arm, i):
    if r["actor"] != s or r["turn"] > LIMIT or r["ask"] != "Priority":
        return
    p = decide(r, arm)
    if p:
        check(
            0 <= p["choice"] < bytes.fromhex(r["x"])[4] and p["choice"] != r["base"],
            "illegal choice",
        )
        return dict(
            index=i, turn=r["turn"], base=r["base"], observation=fingerprint(r), **p
        )


def decisions(ref, s, arm):
    """Read only current visible rows until the first divergence."""
    for i, r in enumerate(ref["rows"]):
        p = vote(r, s, arm, i)
        if p:
            return p


def duel(game, ref, s, arm, first):
    h = Host(game["file"], game["pair"], "115", MODE)
    changes = []
    try:
        row = h.ask("start", game["seed"], 2)
        i = 0
        while "x" in row:
            if i >= 1800:
                row = dict(error="prompt cap")
                break
            if not changes:
                check_root(ref["rows"][i], row)
            p = vote(row, s, arm, i)
            if p:
                if not changes:
                    check(p == first, "different first deviation")
                changes.append(p)
            row = h.ask("play" if i else "finish", p["choice"] if p else row["base"])
            i += 1
        check(changes and ("error" in row or "winner" in row), "invalid game")
        return dict(changes=changes, end=row, prompts=i)
    finally:
        h.close()


def replay(game, s, line, other=None):
    """Reapply only recorded choices. Optionally compare the second policy on this path."""
    h = Host(game["file"], game["pair"], "115", MODE)
    common = True
    try:
        changes = {p["index"]: p for p in line["changes"]}
        check(len(changes) == len(line["changes"]), "duplicate decisions")
        r = h.ask("start", game["seed"], 2)
        i = 0
        while "x" in r:
            if i >= 1800:
                r = dict(error="prompt cap")
                break
            p = changes.pop(i, None)
            if p:
                check(
                    r["actor"] == s
                    and r["turn"] == p["turn"]
                    and r["ask"] == "Priority"
                    and r["base"] == p["base"]
                    and fingerprint(r) == p["observation"],
                    "bad replay",
                )
            if other and common and vote(r, s, other, i) != p:
                common = False
            r = h.ask("play" if i else "finish", p["choice"] if p else r["base"])
            i += 1
        check(
            i == line["prompts"] and not changes and r == line["end"],
            "terminal mismatch",
        )
        return dict(end=r, prompts=i), common
    finally:
        h.close()


def record(a, out, plan, game, i, s):
    ref = load(a / "dev" / f"{i:03}.json.gz")
    check(ref["game"] == game, "reference changed")
    path = out / f"{i:03}-{s}.json.gz"
    if not path.exists():
        rows = {}
        start = cpu()
        for j, arm in enumerate(PLANS):
            if arm in rows:
                continue
            t = cpu()
            first = decisions(ref, s, arm)
            if first is None:
                line = dict(changes=[], end=ref["end"], prompts=len(ref["rows"]))
                proof = None
                common = False
            else:
                line = duel(game, ref, s, arm, first)
                proof, common = replay(game, s, line, PLANS[1] if j == 0 else None)
            rows[arm] = dict(**line, replay=proof, shared=False, cpu=cpu() - t)
            if common and j == 0:
                rows[PLANS[1]] = dict(**line, replay=proof, shared=True, cpu=0.0)
        save(
            path,
            dict(
                plan=plan,
                deal=i,
                seat=s,
                teacher=ref["end"],
                rows=rows,
                cpu=cpu() - start,
            ),
        )
    result = load(path)
    check(
        result["plan"] == plan
        and result["deal"] == i
        and result["seat"] == s
        and result["teacher"] == ref["end"],
        "stale game",
    )
    for arm, line in result["rows"].items():
        check(
            not line["shared"]
            or (
                arm == PLANS[1]
                and line["changes"] == result["rows"][PLANS[0]]["changes"]
            ),
            "invalid shared trajectory",
        )
        if not line["changes"]:
            check(line["end"] == ref["end"] and not line["replay"], "baseline diverged")
        else:
            check(
                line["replay"] == dict(end=line["end"], prompts=line["prompts"]),
                "replay failed",
            )
    return path, result


def report(items):
    check(
        [(r["deal"], r["seat"]) for r in items]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "incomplete panel",
    )
    stats = {}
    values = {}
    for name in ("v115", *PLANS):
        ends = [
            r["teacher"] if name == "v115" else r["rows"][name]["end"] for r in items
        ]
        values[name] = np.array(
            [
                int("error" not in e and e["winner"] == r["seat"])
                for e, r in zip(ends, items, strict=True)
            ]
        )
        v = values[name]
        teacher = values["v115"]
        changes = [] if name == "v115" else [r["rows"][name]["changes"] for r in items]
        stats[name] = dict(
            wins=int(v.sum()),
            errors=sum("error" in e for e in ends),
            rescues=int((v > teacher).sum()),
            lost=int((v < teacher).sum()),
            changes=sum(map(len, changes)),
            changed=sum(map(bool, changes)),
            by_action=dict(Counter(x["reason"] for q in changes for x in q)),
            score=interval(v.reshape(-1, 2).mean(1)),
            vs_v115=interval((v - teacher).reshape(-1, 2).mean(1)),
        )
    d = values["two"] - values["one"]
    return dict(
        games=len(items),
        deals=len(items) // 2,
        stats=stats,
        vs_one=dict(
            gained=int((d > 0).sum()),
            lost=int((d < 0).sum()),
            **interval(d.reshape(-1, 2).mean(1)),
        ),
        cpu=sum(r["cpu"] for r in items),
    )


def run(a, register):
    out = a / "commitment-dev"
    panel = settings("development")
    check(
        load(a / "dev/settings.json") == panel and len(panel["games"]) == 48,
        "wrong panel",
    )
    cfg = out / "settings.json"
    check(register or cfg.exists(), "register first")
    spec = dict(
        development=digest(a / "dev/settings.json"),
        source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
        files={
            n: digest(Path(n))
            for n in ["actor", "train.json", "names.json", "texts.json", "v115.json"]
        },
        refs={f"{i:03}.json.gz": digest(a / f"dev/{i:03}.json.gz") for i in range(48)},
        policies=list(PLANS),
        last_turn=LIMIT,
        primary="Two-turn mana allocation minus v115 outright wins over 96 development games. Count draws and errors as non-wins. Resample both seats together by deal.",
        secondary="One-turn allocation with the same timing rule. Compare with both the two-turn policy and v115.",
        reuse="No divergence on v115 prompts implies an identical game. Verify every changed line by independent replay, sharing only if all proposals also agree during replay.",
    )
    manifest(out, spec)
    plan = digest(cfg)
    if register:
        print("Registered", plan)
        return
    files = {}
    items = []
    for i, g in enumerate(panel["games"]):
        for s in range(2):
            path, r = record(a, out, plan, g, i, s)
            items.append(r)
            files[path.name] = digest(path)
            print(
                len(items),
                i,
                s,
                *[
                    (k, len(v["changes"]), v["end"].get("winner"), round(v["cpu"], 2))
                    for k, v in r["rows"].items()
                ],
                flush=True,
            )
    summary = report(items)
    dest = out / "result.json"
    result = dict(plan=plan, files=files, **summary)
    if dest.exists():
        check(load(dest) == result, "changed result")
    else:
        dest.write_text(json.dumps(result, indent=2) + "\n")
    print(summary)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
