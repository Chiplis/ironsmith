"""Score identity-corrected public predictions at paired teacher turn boundaries."""

from collections import Counter
from pathlib import Path
import sys, json
import numpy as np
import torch

from jepa_features import digest
from jepa_frontier import load, check
from jepa_boundaries import check as aligned
from jepa_worlds import read, manifest
from jepa_hand_data import hands, target, MAX
from jepa_hand_context import observed
from jepa_hand_player import Memory
from jepa_hand_text_live import Corrected
from jepa_hand_sampler import log_specific, exact, multiplicity
from jepa_hand_fit import interval
from jepa_hand_transfer import plan, OUT, CASES


def draws(view, truth, rates, names):
    copies = view["copies"]
    check(
        truth.shape == copies.shape
        and np.all((truth >= 0) & (truth <= copies))
        and 0 < truth.sum() <= MAX,
        "invalid multiset",
    )
    w = np.array([rates[names[t]] for t in view["names"]], dtype=float)
    check(np.all((w > 0.05) & (w < 20)) and len(w) == len(rates), "unmatched rates")
    chosen = np.repeat(w, truth)
    return np.pad(chosen, (0, MAX - len(chosen))), float(w @ (copies - truth))


def score(problems, mult):
    chosen, remaining = map(np.array, zip(*problems))
    log = np.log(exact(chosen, remaining))
    other = log_specific(torch.from_numpy(chosen), torch.from_numpy(remaining)).numpy()
    err = float(abs(log - other).max())
    check(
        np.isfinite(log).all() and max(log + mult) < 1e-6 and err < 1e-5,
        "invalid hand score",
    )
    return log + mult, err


def keys(case):
    return {(q["seat"], q["turn"]) for q in case["queries"]}


def predict(frame, seat, mem, models):
    row = dict(
        actor=seat, turn=frame["turn"], x=frame["x"][seat], base=0, ask="boundary"
    )
    results = [model.predict(mem, row) for model in models]
    check(
        len({tuple(p["frames"]) for p in results}) == 1
        and len({p["mode"] for p in results}) == 1,
        "unpaired predictions",
    )
    return results


def measure(a, cases, jobs, models, seen):
    status = Counter()
    coverage = Counter()
    selected = set()
    rows = []
    items = [[] for p in models]
    mult = []
    for index, c in enumerate(cases):
        job = jobs[c["file"]]
        game = read(a / f"boundaries/{c['file']:04}.json.gz")[c["position"]]
        aligned(game, job, c["seed"])
        wanted = keys(c)
        if "winner" not in game["end"]:
            coverage["failed"] += len(wanted)
            status["failed_deal"] += 1
            continue
        mem = [Memory(i) for i in range(2)]
        for frame in game["turns"]:
            # Each player sees only its own observation. Decode labels after prediction.
            predictions = [predict(frame, i, mem[i], models) for i in (0, 1)]
            raw = [bytes.fromhex(x) for x in frame["x"]]
            actual = hands(raw)
            for s, view in enumerate(observed(raw)):
                check((view["seat"], view["turn"]) == (s, frame["turn"]), "wrong view")
                reason, truth = target(view, actual[s ^ 1])
                status[reason] += 1
                relevant = (s, frame["turn"]) in wanted
                if relevant:
                    wanted.remove((s, frame["turn"]))
                    coverage[reason] += 1
                if truth is None:
                    continue
                for k, p in enumerate(predictions[s]):
                    check(p["mode"] == "model", "unexpected fallback")
                    items[k].append(draws(view, truth, p["weights"], models[k].names))
                unknown = [
                    int(t)
                    for t, n in zip(view["names"], truth, strict=True)
                    if n and int(t) not in seen
                ]
                selected.update(unknown)
                mult.append(multiplicity(view["copies"], truth))
                rows.append(
                    (
                        c["file"],
                        c["seed"],
                        s,
                        frame["turn"],
                        int(relevant),
                        len(unknown),
                    )
                )
        coverage["missing_turn"] += len(wanted)
        if (index + 1) % 20 == 0:
            print("deals", index + 1, len(rows), flush=True)
    check(sum(coverage.values()) == sum(len(keys(c)) for c in cases), "query coverage")
    return (
        np.array(rows, dtype=np.int64),
        items,
        np.array(mult),
        dict(status),
        dict(coverage),
        len(selected),
    )


@torch.inference_mode()
def evaluate(a):
    torch.set_num_threads(1)
    base, *_ = plan(a)
    out = a / OUT
    lock = out / "freeze/settings.json"
    info = load(lock)
    path = out / "lookup.pt"
    check(
        info["weights"] == digest(path)
        and info["plan"] == digest(out / "settings.json"),
        "wrong fit",
    )
    ck = torch.load(path, map_location="cpu", weights_only=True)
    check(
        ck["plan"] == info["plan"] and len(ck["seen"]) == info["seen"], "different plan"
    )
    manifest(
        out / "check",
        dict(
            freeze=digest(lock),
            program=digest(__file__),
            tests=digest(Path(__file__).with_name("test_jepa_hand_transfer.py")),
        ),
    )
    jobs = load(a / "boundaries/settings.json")["jobs"]
    cases = load(a / CASES)["cases"]
    models = (base, Corrected(base.net, ck["lookup"]))
    rows, problems, mult, status, coverage, novel = measure(
        a, cases, jobs, models, set(ck["seen"].tolist())
    )
    hist, eh = score(problems[0], mult)
    name, en = score(problems[1], mult)
    z = np.load(a / "hand-text/scores.npz")
    first = interval(z["name"] - z["history"], z["groups"])
    fmt = np.array([jobs[i]["format"] for i in rows[:, 0]])

    def summarize(mask):
        if not mask.any():
            return dict(hands=0)
        return dict(
            hands=int(mask.sum()),
            deals=len(set(rows[mask, 1])),
            history=float(hist[mask].mean()),
            name=float(name[mask].mean()),
            gain=interval((name - hist)[mask], rows[mask, 0]),
        )

    report = dict(
        settings=digest(out / "check/settings.json"),
        status=status,
        coverage=coverage,
        novel=novel,
        errors=[eh, en],
        original_posthoc=first,
        all=summarize(rows[:, 0] >= 0),
        queried=summarize(rows[:, 4] == 1),
        unseen=summarize(rows[:, 5] > 0),
        formats={f: summarize(fmt == f) for f in sorted(set(fmt))},
    )
    scores = out / "scores.npz"
    np.savez_compressed(scores, rows=rows, history=hist, name=name, formats=fmt)
    report["scores"] = digest(scores)
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print({k: v for k, v in report.items() if k != "formats"})


if __name__ == "__main__":
    evaluate(Path(sys.argv[1]))
