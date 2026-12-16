"""Match locked public land decisions to the archived counterfactual and teacher."""

from collections import Counter
from pathlib import Path
import sys, json
import numpy as np
from jepa_features import digest
from jepa_deltas import check_game
from jepa_frontier import check, load
from jepa_land_survey import register, total
from jepa_land_payment import evaluate
from jepa_recurrence import priority
from jepa_worlds import fingerprint, manifest

HERE = Path(__file__).resolve().parent


def follow(seq, end, seat, turn):
    """Record attempted casts. Later prompts provide partial evidence about payment."""
    casts = []
    life = None
    for r in seq:
        if r["turn"] != turn:
            break
        if r["actor"] != seat:
            continue
        if life is None:
            life = r["life"][seat]
        if r["ask"] == "Priority":
            action, card = priority(r)[0][r["base"]]
            if action == "cast":
                casts.append(card)
    return dict(
        win=int(end["winner"] == seat),
        draw=end["winner"] is None,
        next_life=life,
        casts=casts,
    )


def resolve(g, c, texts):
    seat, turn = c["seat"], c["turn"]
    (b,) = [r for r in g["branches"] if r["turn"] == turn]
    root = [i for i, row in enumerate(g["rows"]) if row["turn"] == turn][b["index"]]
    q = g["rows"][root]
    check(
        b["seat"] == seat == q["actor"]
        and q == b["rows"][0]
        and q["ask"] == "May"
        and q["base"] == c["base"] == b["base"] == 1 - b["other"]
        and b["actions"] == ["may", "may"]
        and fingerprint(q) == c["observation"],
        "wrong branch",
    )
    check(
        evaluate(bytes.fromhex(q["x"]), seat, texts) == c["vote"]
        and q["life"][seat] == c["vote"]["life"],
        "choice mismatch",
    )
    paths = [
        follow(g["rows"][root + 1 :], g["end"], seat, turn),
        follow(b["rows"][1:], b["end"], seat, turn),
    ]
    return dict(
        index=root,
        seed=c["seed"],
        seat=seat,
        turn=turn,
        observation=c["observation"],
        pair=sorted(g["pair"]),
        base=c["base"],
        choice=c["vote"]["choice"],
        decline=paths[c["base"]],
        pay=paths[1 - c["base"]],
    )


def compare(rows, seed):
    check(len(rows) > 0, "no outcomes")
    pairs = [tuple(r["pair"]) for r in rows]
    groups = {p: i for i, p in enumerate(sorted(set(pairs)))}
    group = np.array([groups[p] for p in pairs])
    n = np.bincount(group)
    b = np.random.default_rng(seed).integers(len(n), size=(10000, len(n)))

    def effect(a, z):
        d = a - z
        sums = np.bincount(group, weights=d)
        boot = sums[b].sum(1) / n[b].sum(1)
        return dict(
            gained=int((d > 0).sum()),
            lost=int((d < 0).sum()),
            mean=float(d.mean()),
            distinct_rescues=len(
                {r["seed"] for r, k in zip(rows, d, strict=True) if k > 0}
            ),
            interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
        )

    payments = np.array([r["choice"] for r in rows], dtype=bool)
    flip = np.array([r["base"] for r in rows], dtype=bool)
    no, yes = np.array([[r[k]["win"] for k in ["decline", "pay"]] for r in rows]).T
    cond = np.where(payments, yes, no)
    teacher = np.where(flip, yes, no)
    actions = np.array(
        [[int(bool(r[k]["casts"])) for k in ["decline", "pay"]] for r in rows]
    )
    delta = Counter()
    for r in rows:
        u, v = r["decline"]["next_life"], r["pay"]["next_life"]
        delta[str(v - u) if u is not None and v is not None else "unobserved"] += 1
    return dict(
        decisions=len(rows),
        matchups=len(n),
        deals=len(set(r["seed"] for r in rows)),
        payments=int(payments.sum()),
        teacher_paid=int(flip.sum()),
        wins=dict(
            decline=int(no.sum()),
            pay=int(yes.sum()),
            rule=int(cond.sum()),
            teacher=int(teacher.sum()),
        ),
        rule_vs_decline=effect(cond, no),
        always_vs_decline=effect(yes, no),
        rule_vs_pay=effect(cond, yes),
        rule_vs_teacher=effect(cond, teacher),
        life_difference=dict(delta),
        attempts={
            name: dict(
                decline=int(actions[mask, 0].sum()),
                pay=int(actions[mask, 1].sum()),
                pay_only=int((actions[mask, 1] > actions[mask, 0]).sum()),
                decline_only=int((actions[mask, 1] < actions[mask, 0]).sum()),
            )
            for name, mask in (("pay", payments), ("decline", ~payments))
        },
    )


def run(a):
    out, plan, _, texts = register(a)
    vote = out / "votes/settings.json"
    selected = load(vote)
    panel = selected["card-data-0"]
    cases = panel["votes"]
    spec = load(out / "settings.json")
    check(
        selected["plan"] == digest(out / "settings.json")
        and panel["counts"] == total(cases),
        "wrong plan",
    )
    check(
        len(set((c["seed"], c["turn"]) for c in cases)) == len(cases)
        and all(
            c["shard"] == c["job"] // 8 and c["shard"] in spec["train"] for c in cases
        ),
        "duplicate or unplanned case",
    )
    manifest(
        out / "paired",
        dict(
            plan=selected["plan"],
            votes=digest(vote),
            code={
                k: digest(HERE / k)
                for k in ("jepa_land_pairs.py", "test_jepa_land_pairs.py")
            },
            recurrence=digest(a / "v90/jepa_recurrence.py"),
        ),
    )
    results = []
    last = None
    for i, c in enumerate(cases):
        j = c["job"]
        if j != last:
            f = a / f"card-games-0/{j:04}.json.gz"
            check(digest(f) == panel["raw"][str(j)], "different trajectories")
            batch = load(f)
            last = j
        job = plan[j]
        s = c["seed"]
        g = batch[job["seeds"].index(s)]
        check_game(g, job, s)
        results.append(resolve(g, c, texts))
        if (i + 1) % 10 == 0:
            print("matched", i + 1, flush=True)
    summary = compare(results, spec["seed"])
    manifest(
        out / "paired/result",
        dict(
            config=digest(out / "paired/settings.json"), rows=results, summary=summary
        ),
    )
    print(summary)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
