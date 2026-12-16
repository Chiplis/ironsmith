"""Paired test of card-identity sampling on known v115 training forks."""

from pathlib import Path
from collections import Counter
import argparse, json, sys
import torch
import numpy as np
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_panel import reference
from jepa_hand_player import Memory, WeightedHost
from jepa_hand_text_live import Corrected
from jepa_match import Watch
from jepa_symmetric import live, replay
from jepa_symmetric_panel import register as original
from jepa_symmetric_report import independent, paired_interval, summarize
from jepa_views import Views
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, check_root, fingerprint, manifest, read, save

HERE = Path(__file__).resolve().parent
OUT = "identity-panel"


def register(a):
    folder, cases, weights, base, old, _ = original(a)
    score = load(a / "hand-transfer/result.json")
    info = load(a / "hand-transfer/freeze/settings.json")
    check(
        score["all"]["hands"] == 4430
        and max(score["errors"]) < 1e-5
        and info["plan"] == digest(a / "hand-transfer/settings.json")
        and info["weights"] == digest(a / "hand-transfer/lookup.pt"),
        "wrong fit",
    )
    meta = load(a / "hand-transfer/settings.json")
    check(
        all(digest(a / k) == v for k, v in meta["inputs"].items()),
        "prior inputs changed",
    )
    prior = load(folder / "result.json")
    check(prior["votes"] == digest(folder / "votes/settings.json"), "votes changed")
    votes = {
        r["id"]: r
        for r in load(folder / "votes/settings.json")["rows"]
        if r["arm"] == "history" and r["eligible"]
    }
    check(
        len(votes) == 200
        and len(cases) == 123
        and set(votes) == {q["id"] for c in cases for q in c["queries"] if q["broad"]},
        "wrong decision set",
    )
    ck = torch.load(
        a / "hand-transfer/lookup.pt", map_location="cpu", weights_only=True
    )
    check(ck["plan"] == info["plan"], "other adjustment")
    adjusted = Corrected(base.net, ck["lookup"])
    src = [
        "symmetric/result.json",
        "symmetric/settings.json",
        "symmetric/votes/settings.json",
        "symmetric/analysis/settings.json",
        "hand-transfer/freeze/settings.json",
        "hand-transfer/lookup.pt",
        "hand-transfer/result.json",
        "hand-transfer/settings.json",
        "hand-refit/history.pt",
        "hand-panel/result.json",
        "resample-panel/deals/settings.json",
        "triage/predictions.npz",
        "path-fit-38/weights/settings.json",
        "actor-extend",
        "v111/jepa_hand_text_live.py",
        "v90/jepa_pool_audit.py",
        "v97/jepa_symmetric_report.py",
        "v97/jepa_symmetric.py",
        "v97/jepa_symmetric_panel.py",
    ]
    program = {
        f: digest(HERE / f)
        for f in ("jepa_identity_panel.py", "test_jepa_identity_panel.py")
    }
    out = a / OUT
    manifest(
        out,
        dict(
            inputs={k: digest(a / k) for k in src},
            code=program,
            primary="Card identity minus history in net rescues on 2388 training interventions. Bootstrap 110 unordered matchup groups with zeros, 10000 replicates, seed 9713.",
            secondary="Repeat by 406 deals, seed 9714. Count distinct rescues, harms, missing or insufficient draws and forecast prompts. Paired first move and salts, same v115, symmetric static-5, four attempts, 0.032 mean and -0.01 floor.",
            design="Only the 200 broad-menu interventions with nonzero results need forecasts. Regenerate v115 prefixes. Rebuild both priors. Repeat the first deal with the corrected prior and reproduce the corresponding original forecast. Verify all 200 decisions and freeze them before the outcome join.",
            scope="Reused training deals and known baseline. A change can affect later prompts in actual play. No game-strength or throughput estimate.",
        ),
    )
    return out, cases, weights, base, adjusted, old, votes


def run_case(a, c, prior, encoder, weights):
    start = cpu()
    ref = reference(a, c)
    take = {q["index"]: q for q in c["queries"] if q["broad"]}
    check(take and len(take) == sum(q["broad"] for q in c["queries"]), "repeated index")
    native = Host("train.json", c["pair"], "115", MODE, actor=a / "actor-extend")
    memories = [Memory(i) for i in range(2)]
    items = []
    try:
        h = Watch(native, segments=True)
        row = h.ask("start", c["seed"], 2)
        for j in range(max(take) + 1):
            check_root(ref[j], row)
            m = memories[row["actor"]]
            m.observe(row)
            if j in take:
                q = take[j]
                check(
                    (
                        row["actor"],
                        row["turn"],
                        row["ask"],
                        fingerprint(row),
                        row["base"],
                    )
                    == (q["seat"], q["turn"], q["ask"], q["obs"], q["choices"][0]),
                    "different prompt",
                )
                p = prior.predict(m, row)
                r = live(
                    WeightedHost(h, p["weights"]),
                    encoder,
                    row,
                    q["choices"][1],
                    weights,
                )
                items.append(dict(id=q["id"], index=j, prior=p, record=r))
            if j < max(take):
                row = h.ask("play", row["base"])
    finally:
        native.close()
    return dict(items=items, cpu=cpu() - start)


def check_vote(q, c, r, v, w):
    check(
        v["id"] == q["id"]
        and v["eligible"]
        and v["deal"] == c["seed"]
        and v["turn"] == q["turn"]
        and v["seat"] == q["seat"],
        "wrong comparison",
    )
    check(
        r["choices"] == q["choices"] and r["observation"] == q["obs"],
        "different choices",
    )
    replay(r, w)
    gaps = independent(r, w["fixed"]["weights"])
    return dict(
        id=q["id"],
        deal=c["seed"],
        seat=q["seat"],
        turn=q["turn"],
        gaps=gaps,
        status=r["status"],
        attempts=len(r["samples"]),
        prompts=r["prompts"],
        change=r["status"] == "change",
    )


def validate(a, c, chunk, plan, w, base, adjusted, old, votes, repeat):
    check(
        chunk["plan"] == plan
        and set(chunk)
        == (
            {"plan", "identity", "repeat", "control"}
            if repeat
            else {"plan", "identity"}
        ),
        "wrong replication",
    )
    if repeat:
        check(
            chunk["identity"]["items"] == chunk["repeat"]["items"],
            "unstable identity draw",
        )
    ref = reference(a, c)
    result = []
    tasks = sorted((q for q in c["queries"] if q["broad"]), key=lambda q: q["index"])
    for arm, prior in (("identity", adjusted), ("control", base)):
        if arm not in chunk:
            continue
        for q, it in zip(tasks, chunk[arm]["items"], strict=True):
            k, j = q["id"], q["index"]
            memory = Memory(q["seat"])
            for row in ref[:j]:
                if row["actor"] == q["seat"]:
                    memory.observe(row)
            check((it["id"], it["index"]) == (k, j), "different query")
            control = base.predict(memory, ref[j])
            check(control == old["history", k]["prior"], "control mismatch")
            new = prior.predict(memory, ref[j])
            check(
                new == it["prior"]
                and new["frames"] == control["frames"]
                and new["mode"] == control["mode"]
                and new["weights"].keys() == control["weights"].keys(),
                "unmatched information",
            )
            v = votes[k]
            row = check_vote(q, c, it["record"], v, w)
            if arm == "control" or new == control:
                check(
                    all(
                        row[key] == v[key]
                        for key in ("gaps", "status", "attempts", "prompts")
                    ),
                    "changed control draws",
                )
            if arm == "identity":
                result.append(dict(row, updated=new != control))
    return result


def contrast(rows, votes, p):
    y, group, deal = (p[k] for k in ("y", "group", "deal"))
    check(
        len(y) == 2388
        and np.count_nonzero(y) == 201
        and np.isin(y, [-1, 0, 1]).all()
        and len(set(group)) == 110
        and len(set(deal)) == 406,
        "wrong denominator",
    )
    check(
        sorted(r["id"] for r in rows) == sorted(votes) and len(rows) == 200,
        "incomplete comparison",
    )
    base = np.zeros(len(y), int)
    new = base.copy()
    for row in rows:
        i = row["id"]
        check(
            0 <= i < len(y)
            and y[i] != 0
            and all(p[k][i] == row[k] == votes[i][k] for k in ("deal", "seat", "turn")),
            "wrong label",
        )
        base[i] = int(votes[i]["accept"]["symmetric"])
        new[i] = int(row["change"])
    d = (new - base) * y
    return dict(
        history=summarize(base, y, deal),
        identity=summarize(new, y, deal),
        difference=dict(
            net=int(d.sum()),
            changed=int(np.count_nonzero(d)),
            better=int((d > 0).sum()),
            worse=int((d < 0).sum()),
            deals=len(set(deal[d != 0])),
            matchup95=paired_interval(d, group, 9713),
            deal95=paired_interval(d, deal, 9714),
        ),
        updated=sum(r["updated"] for r in rows),
        status=dict(Counter(r["status"] for r in rows)),
        control_status=dict(Counter(v["status"] for v in votes.values())),
        prompts=sum(r["prompts"] for r in rows),
        control_prompts=sum(v["prompts"] for v in votes.values()),
    )


def run(a, register_only=False, limit=0):
    torch.set_num_threads(1)
    out, cases, w, base, adjusted, old, votes = register(a)
    plan = digest(out / "settings.json")
    print("registered", plan, len(votes), flush=True)
    if register_only:
        return
    enc = Views(a)
    files = {}
    rows = []
    total = 0.0
    for i, c in enumerate(cases):
        path = out / f"{i:03}.json.gz"
        if not path.is_file():
            item = dict(plan=plan, identity=run_case(a, c, adjusted, enc, w))
            if not i:
                item.update(
                    repeat=run_case(a, c, adjusted, enc, w),
                    control=run_case(a, c, base, enc, w),
                )
            validate(a, c, item, plan, w, base, adjusted, old, votes, i == 0)
            save(path, item)
        data = read(path)
        rows.extend(validate(a, c, data, plan, w, base, adjusted, old, votes, i == 0))
        files[path.name] = digest(path)
        total += sum(x["cpu"] for k, x in data.items() if k != "plan")
        print(i + 1, len(rows), round(total, 2), flush=True)
        if limit and len(files) == limit and len(files) < len(cases):
            return
    check(
        len(files) == 123 and len(rows) == 200 and register(a)[1] == cases,
        "incomplete or changed inputs",
    )
    manifest(out / "votes", dict(plan=plan, files=files, rows=rows, cpu_seconds=total))
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as p:
        r = contrast(rows, votes, p)
    check(
        r["history"]
        == load(a / "symmetric/result.json")["samplers"]["history"]["methods"][
            "symmetric"
        ],
        "baseline drift",
    )
    r.update(votes=digest(out / "votes/settings.json"), plan=plan)
    path = out / "result.json"
    if path.exists():
        check(load(path) == r, "report changed")
    else:
        path.write_text(json.dumps(r, indent=2) + "\n")
    print(r, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--register-only", action="store_true")
    p.add_argument("--limit", type=int, default=0)
    args = p.parse_args()
    run(args.root, args.register_only, args.limit)
