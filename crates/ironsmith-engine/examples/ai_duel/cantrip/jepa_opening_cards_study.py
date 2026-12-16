"""Measure London hand corrections on held training lists, then try one locked rule on dev."""

from pathlib import Path
import sys
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import check, load
from jepa_opening_cards import Model, ARMS, PENALTY, SEED, PAIR_SCALE, duel_pairs
from jepa_london import CUTOFF, Opening
from jepa_london_study import compare
from jepa_sevens import validate
from jepa_transformer import text_table
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent


def register(a):
    out = a / "opening-cards"
    items = [
        "sevens/settings.json",
        "sevens/result.json",
        "london-study/settings.json",
        "london-study/heads/settings.json",
        "london-study/result.json",
        "london-study/games.npz",
        "london-study/audit.json",
    ]
    ref = load(a / "london-study/result.json")
    check(
        all(
            digest(a / k) == ref[v]
            for k, v in zip(
                items[1:4] + [items[5]], ["sevens", "plan", "heads", "games"]
            )
        )
        and load(a / items[-1])["source"] == digest(a / items[4]),
        "changed prior",
    )
    cfg = load(a / items[0])
    check(
        len(cfg["jobs"]) == 608
        and all(digest(k) == v for k, v in cfg["files"].items()),
        "wrong training files",
    )
    deps = [
        "jepa_london",
        "jepa_london_study",
        "jepa_curve",
        "jepa_sevens",
        "jepa_features",
        "jepa_frontier",
        "jepa_transformer",
        "jepa_worlds",
        "network",
    ]
    check(
        all(
            Path(sys.modules[k].__file__).resolve()
            == (a / "v87" / (k + ".py")).resolve()
            for k in deps
        ),
        "use the frozen v87 imports",
    )
    manifest(
        out,
        dict(
            source={
                p: digest(HERE / p)
                for p in (
                    "jepa_opening_cards.py",
                    "jepa_opening_cards_study.py",
                    "test_jepa_opening_cards.py",
                )
            },
            inputs={k: digest(a / k) for k in items},
            deps={k: digest(a / "v87" / (k + ".py")) for k in deps},
            external={
                k: digest(k)
                for k in ("train.json", "names.json", "v125-64.pt", "v115.json")
            },
            arms=list(ARMS),
            penalty=PENALTY,
            pair_scale=float(PAIR_SCALE),
            seed=SEED,
            cutoff=CUTOFF,
            method="Frozen v87 roles logit plus a fitted correction on each first seven v115 kept. Center name and pair multiplicities on a random seven from that deck, then share logits through the Cantrip text table or through the training vocabulary. Never pass a replacement hand. Fixed penalty, no tuning on the check lists.",
            primary="Name and pair effects minus frozen roles in mean conditional log loss per seat, on all 180 training check matchups. Pair different winners with identical ordered decks. Resample whole matchups using the London study protocol. Lower is better. Reused exploratory benchmark.",
            secondary="Name, text and permuted text versus roles. Contrast text with permuted text and pairs with names. Report seats from unfamiliar decks separately.",
            decisions="Save all scores before reading the development intervention outcomes. For the pair arm alone compare to v115 with one extra redraw below -0.15 log odds. No cancellations. All 96 seats count, errors count as nonwins. This is exploratory.",
        ),
    )
    return out


def dataset(a, part, decks, roles):
    setting = load(a / "sevens/settings.json")
    report = load(a / "sevens/result.json")
    with np.load(a / "london-study/games.npz", allow_pickle=False) as p:
        games = {
            k: p[part + "_" + k]
            for k in ("seed", "group", "order", "fold", "winner", "keep", "roles")
        }
    train = part == "fit"
    samples = {}
    folds = {}
    for j, job in enumerate(setting["jobs"]):
        if (job["fold"] == 0) != train:
            continue
        path = a / "sevens" / f"{j:03}.json.gz"
        check(digest(path) == report["files"][path.name], "bad hands")
        obs = load(path)
        check(obs["plan"] == report["plan"], "stale hand")
        row = obs["record"]
        validate(row, job, decks)
        check(folds.setdefault(j // 2, job["fold"]) == job["fold"], "wrong fold")
        for g in row["games"]:
            seed = g["seed"]
            check(seed not in samples, "duplicate opening")
            samples[seed] = (
                j // 2,
                job["pair"][::-1] if seed & 1 else job["pair"],
                [v["initial"] for v in g["seats"]],
            )
    check(
        len(folds) == (124 if train else 180) and len(samples) == 12 * len(folds),
        "incomplete",
    )
    offers = []
    for i, seed in enumerate(games["seed"]):
        group, order, hands = samples[int(seed)]
        check(
            group == games["group"][i]
            and folds[group] == games["fold"][i]
            and games["order"][i].tolist() == order,
            "misaligned hand",
        )
        for s, info in enumerate(hands):
            check(
                info["actor"] == s
                and games["keep"][i, s, 0] == int(not info["redraw"]),
                "unaligned seat",
            )
            offers.append((info, decks[order[s]]["main"]))
    return games, offers, (games["roles"] @ roles).reshape(-1), folds


def evaluate(model, heads, checkset, known, reference):
    games, offers, base, folds = checkset
    x, y = duel_pairs(games)
    check(
        len(x) == reference["test_pairs"] == 1707
        and (games["fold"][x] == games["fold"][y]).all(),
        "invalid paired evaluation",
    )
    predicted = model.predict(offers, base, heads)
    mask = ~np.isin(games["order"][x], list(known))
    group = np.broadcast_to(games["group"][x, None], mask.shape)
    check((mask.sum(1) == games["fold"][x]).all(), "wrong transfer fold")
    both = (games["keep"][x, :, 0] + games["keep"][y, :, 0]) == 2
    result = {}
    scores = {}
    for arm, z in predicted.items():
        p = z.reshape(-1, 2)
        sign = (games["winner"][x] - games["winner"][y])[:, None] * np.array([1, -1])
        v = np.logaddexp(0.0, -sign * (p[x] - p[y]))
        scores[arm] = v
        result[arm] = dict(
            log_loss=float(v.mean()),
            novel=float(v[mask].mean()),
            regular=float(v[~mask].mean()),
            both_kept=float(v[both].mean()),
            extra_redraws=int((z < CUTOFF).sum()),
        )
    check(
        abs(result["roles"]["log_loss"] - reference["methods"]["roles"]["log_loss"])
        < 1e-10,
        "reference drift",
    )
    contrasts = {}
    for k, b in [(name, "roles") for name in ARMS] + [
        ("text", "permuted"),
        ("pair", "name"),
    ]:
        delta = scores[k] - scores[b]
        contrasts[k + "-" + b] = dict(
            all=compare(delta.mean(1), group[:, 0], folds),
            novel=compare(delta[mask], group[mask], folds),
            both_kept=compare(delta[both], group[both], folds),
        )
    return dict(
        pairs=len(x), novel_seats=int(mask.sum()), methods=result, contrasts=contrasts
    )


def dev(a, out, src, model, heads, roles, plan):
    games = load(a / "dev/settings.json")
    check(
        games["split"] == "development"
        and len(games["games"]) == 48
        and load(a / "london/settings.json")["schedule"]
        == digest(a / "dev/settings.json"),
        "wrong development split",
    )
    player = Opening(src["cards"])
    offers = []
    offsets = []
    inputs = {}
    for i, g in enumerate(games["games"]):
        for seat in range(2):
            f = f"london/{i:03}-{seat}.json.gz"
            inputs[f] = digest(a / f)
            record = load(a / f)
            info = {k: record["probe"][k] for k in ("actor", "redraw", "hand")}
            check(
                record["seed"] == g["seed"]
                and g["file"] == "train.json"
                and record["seat"] == seat == info["actor"],
                "bad opening",
            )
            me = seat ^ (g["seed"] & 1)
            own, opp = [src["decks"][g["pair"][j]]["main"] for j in (me, 1 - me)]
            offers.append((info, own))
            offsets.append(player.encode(info, own, opp)["roles"] @ roles)
    pred = model.predict(offers, np.array(offsets), heads)
    scores = {k: v.tolist() for k, v in pred.items()}
    extra = [i for i, s in enumerate(scores["pair"]) if s < CUTOFF]
    manifest(
        out / "dev",
        dict(
            plan=plan,
            schedule=digest(a / "dev/settings.json"),
            hands=inputs,
            heads=digest(out / "fit/settings.json"),
            scores=scores,
            extra=extra,
        ),
    )
    gains = []
    events = []
    errors = [0, 0]
    refs = {}
    for j, (info, _) in enumerate(offers):
        i, s = divmod(j, 2)
        p = f"redraw-effects/{i:03}-{s}.json.gz"
        record = load(a / p)
        refs[p] = digest(a / p)
        check(
            info == record["info"]
            and record["seat"] == s
            and record["game"] == games["games"][i]
            and not (j in extra and info["redraw"]),
            "different development intervention",
        )
        base = record["teacher"]
        alt = record["other"] if j in extra else base
        result = [int("error" not in r and r.get("winner") == s) for r in (base, alt)]
        for q, r in enumerate((base, alt)):
            errors[q] += int("error" in r)
        gains.append(result)
        if j in extra:
            events.append(dict(deal=i, seat=s, wins=result))
    delta = np.diff(np.array(gains), axis=1).reshape(48, 2).mean(1)
    return dict(
        votes=digest(out / "dev/settings.json"),
        references=refs,
        changes=len(extra),
        wins=np.sum(gains, 0).tolist(),
        gained=gains.count([0, 1]),
        lost=gains.count([1, 0]),
        events=events,
        errors=errors,
        paired=compare(delta, np.arange(48), range(48)),
    )


def study(a, out):
    plan = digest(out / "settings.json")
    source = load(Path("train.json"))
    decks = source["decks"]
    reference = load(a / "london-study/result.json")
    roles = np.array(
        load(a / "london-study/heads/settings.json")["heads"]["roles"]["weights"]
    )
    fitset = dataset(a, "fit", decks, roles)
    training, offers, prior, _ = fitset
    known = set(training["order"].flatten().tolist())
    check(
        len(known) == 48 and len(duel_pairs(training)[0]) == 1150, "wrong fitting fold"
    )
    model = Model(
        load(Path("names.json")),
        text_table()[1:],
        [decks[i]["main"] for i in sorted(known)],
    )
    heads = model.train(offers, training, prior)
    manifest(
        out / "fit",
        dict(
            plan=plan,
            lists=sorted(known),
            heads={k: v.tolist() for k, v in heads.items()},
        ),
    )
    print(
        "Fitted",
        digest(out / "fit/settings.json"),
        [len(v) for v in heads.values()],
        flush=True,
    )
    testset = dataset(a, "check", decks, roles)
    check(
        not set(training["seed"]) & set(testset[0]["seed"])
        and not set(training["group"]) & set(testset[0]["group"]),
        "overlap",
    )
    test = evaluate(model, heads, testset, known, reference)
    manifest(
        out / "evaluation",
        dict(plan=plan, heads=digest(out / "fit/settings.json"), **test),
    )
    print(test["methods"], test["contrasts"]["pair-roles"], flush=True)
    d = dev(a, out, source, model, heads, roles, plan)
    manifest(out / "comparison", dict(plan=plan, **d))
    print(
        "Development", {k: v for k, v in d.items() if k not in ("references", "events")}
    )


if __name__ == "__main__":
    torch.set_num_threads(1)
    a = Path(sys.argv[1])
    out = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        study(a, out)
