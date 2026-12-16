"""Counterfactual London decisions on fresh training shuffles, with v115 continuing."""

from collections import Counter, defaultdict
from itertools import combinations
from pathlib import Path
from contextlib import closing
import hashlib, json, resource, subprocess, sys, time
import numpy as np
import torch
from jepa_london import Opening, CUTOFF
from jepa_features import digest
from jepa_frontier import check, load
from jepa_opening_cards import Model, ARMS
from jepa_sevens import validate
from jepa_transformer import text_table
from jepa_worlds import manifest, save, Host, MODE, fingerprint

HERE = Path(__file__).resolve().parent
START = 263500000
COUNT = 16
POLICIES = ("roles", "text", "permuted")
FORMATS = ("legacy", "modern", "pauper", "pioneer", "standard", "vintage")
BOOT_SEED = 261235


def schedule(decks, held, known):
    buckets = defaultdict(list)
    check(
        len(known) == 48 and len(held) == 24 and not known & held,
        "wrong training split",
    )
    for idx in sorted(held):
        record = decks[idx]
        check(record["split"] == "train", "non-training list")
        buckets[record["format"]].append(idx)
    check(
        set(buckets) == set(FORMATS) and all(len(v) == 4 for v in buckets.values()),
        "wrong formats",
    )
    jobs = []
    for fmt in FORMATS:
        for pair in combinations(buckets[fmt], 2):
            k = len(jobs)
            jobs.append(
                dict(
                    format=fmt,
                    pair=list(pair),
                    seeds=[START + 100 * k + i for i in range(COUNT)],
                )
            )
    return jobs


def register(a):
    out = a / "opening-fresh"
    ref = a / "opening-cards"
    locked = load(ref / "settings.json")
    fit = load(ref / "fit/settings.json")
    check(
        fit["plan"] == digest(ref / "settings.json") and CUTOFF == locked["cutoff"],
        "wrong checkpoint",
    )
    check(
        digest(a / "v133/jepa_opening_cards.py")
        == locked["source"]["jepa_opening_cards.py"],
        "wrong features",
    )
    for k, h in locked["external"].items():
        check(digest(k) == h, "changed external")
    for k, h in locked["inputs"].items():
        check(digest(a / k) == h, "changed input")
    cfg = load(a / "sevens/settings.json")
    check(
        digest(a / "actor-opening-training") == cfg["actor"]
        and digest(a / "actor-open") == load(a / "london/settings.json")["actor"],
        "changed opening simulator",
    )
    held = set(i for g in cfg["jobs"] if g["fold"] == 2 for i in g["pair"])
    known = set(fit["lists"])
    decks = load(Path("train.json"))["decks"]
    jobs = schedule(decks, held, known)
    old = set(s for g in cfg["jobs"] for s in g["seeds"])
    seeds = {s for j in jobs for s in j["seeds"]}
    check(
        len(seeds) == 36 * COUNT and not seeds & old and all(s >= START for s in seeds),
        "seed leakage",
    )
    extras = [
        "jepa_opening",
        "jepa_intervene",
        "jepa_sevens",
        "search",
        "jepa_features",
        "jepa_transformer",
        "network",
        "jepa_worlds",
        "jepa_london",
        "jepa_curve",
        "jepa_frontier",
    ]
    check(
        all(
            Path(sys.modules[k].__file__).resolve()
            == (a / "v88" / (k + ".py")).resolve()
            for k in extras
            if k in sys.modules
        ),
        "wrong imports",
    )
    manifest(
        out,
        dict(
            games=jobs,
            cutoff=CUTOFF,
            arms=list(POLICIES),
            bootstrap=BOOT_SEED,
            training=fit["plan"],
            heads=digest(ref / "fit/settings.json"),
            deps={k: digest(a / "v88" / (k + ".py")) for k in extras},
            native={
                k: digest(a / k)
                for k in ("actor-open", "actor-public", "actor-opening-training")
            },
            external={
                k: digest(k)
                for k in ("v115.json", "names.json", "train.json", "v125-64.pt")
            },
            source={
                k: digest(HERE / k)
                for k in ("jepa_opening_fresh.py", "test_jepa_opening_fresh.py")
            },
            design="Freeze all 1152 opening decisions before playing any. Two seats on 16 new shuffles of each of 36 unordered pairs of training lists outside the fitting set. Compare only initial seven-card offers, ignoring later hands. On the union of additional redraws, play both first actions with v115 continuing on both sides. Agreed keeps and v115 redraws have exactly zero effect and require no game. Reproduce both branches independently on the first intervention in each format and all changes in win credit.",
            primary="Text minus v115 outright wins divided by all 1152 opportunities. Errors count as nonwins. Percentile interval with 12000 draws of whole matchups stratified by format. Also report text minus roles and text minus permuted. This estimates a change, not an absolute win rate. Training diagnostic on new deals, with training decklists previously used to check rankings.",
        ),
    )
    return out, jobs


def parameters(a):
    corpus = load(Path("train.json"))
    fit = load(a / "opening-cards/fit/settings.json")
    roles = np.array(
        load(a / "london-study/heads/settings.json")["heads"]["roles"]["weights"]
    )
    model = Model(
        load(Path("names.json")),
        text_table()[1:],
        [corpus["decks"][j]["main"] for j in fit["lists"]],
    )
    return (
        corpus["decks"],
        Opening(corpus["cards"]),
        model,
        roles,
        {k: np.array(fit["heads"][k]) for k in ARMS},
    )


def recommend(info, lists, enc, model, roles, heads):
    check(
        set(info) == {"hand", "actor", "redraw"}
        and len(lists) == 2
        and info["actor"] in (0, 1),
        "visible offer only",
    )
    s = info["actor"]
    base = enc.encode(info, lists[s], lists[1 - s])["roles"] @ roles
    z = model.predict([(info, lists[s])], np.array([base]), heads)
    values = {k: float(z[k][0]) for k in POLICIES}
    requested = [k for k in POLICIES if values[k] < CUTOFF]
    check(not info["redraw"] or not requested, "redraw changed")
    return dict(info=info, scores=values, request=requested)


def ordered(decks, job, seed):
    return [decks[job["pair"][s ^ (seed & 1)]]["main"] for s in range(2)]


def obtain(a, out, jobs, args):
    decks, *model = args
    raw = out / "deals"
    raw.mkdir(exist_ok=True)
    plan = digest(out / "settings.json")
    votes = []
    files = {}
    with subprocess.Popen(
        [a / "actor-opening-training", "opening-training"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as child:
        for i, job in enumerate(jobs):
            f = raw / f"{i:02}.json.gz"
            if not f.exists():
                print(
                    json.dumps([job["pair"], job["seeds"]]),
                    file=child.stdin,
                    flush=True,
                )
                resp = json.loads(child.stdout.readline())
                validate(resp, job, decks)
                # Do not retain or score replacement cards.
                offers = [[v["initial"] for v in g["seats"]] for g in resp["games"]]
                save(f, dict(plan=plan, offers=offers, job=job))
            rows = load(f)
            check(rows["plan"] == plan and rows["job"] == job, "stale deal")
            files[f.name] = digest(f)
            for seed, pair in zip(job["seeds"], rows["offers"], strict=True):
                lists = ordered(decks, job, seed)
                check([x["actor"] for x in pair] == [0, 1], "invalid seats")
                for info in pair:
                    votes.append(
                        dict(group=i, seed=seed, **recommend(info, lists, *model))
                    )
            if i % 6 == 5:
                print("Scored", i + 1, len(votes), flush=True)
        child.stdin.close()
        check(not child.stdout.read() and child.wait() == 0, "opening reader failed")
    check(len(votes) == 1152, "missing offers")
    manifest(out / "votes", dict(plan=plan, files=files, offers=votes))
    print(
        "Locked",
        digest(out / "votes/settings.json"),
        Counter(k for v in votes for k in v["request"]),
        sum(bool(v["request"]) for v in votes),
        flush=True,
    )
    return votes


def simulate(h, seed, seat, redraw):
    row = h.ask("start_opening", seed, seat, redraw)
    trace = hashlib.sha256()
    n = 0
    while "x" in row:
        if n >= 1800:
            row = dict(error="prompt cap")
            break
        trace.update(
            json.dumps(
                [fingerprint(row), row["base"], row["turn"], row["actor"]]
            ).encode()
        )
        row = h.ask("play" if n else "finish", row["base"])
        n += 1
    check(("winner" in row) != ("error" in row), "malformed endpoint")
    return dict(
        end={k: row[k] for k in ("winner", "error", "turn", "life") if k in row},
        prompts=n,
        trace=trace.hexdigest(),
    )


def both(actor, job, vote):
    seed = vote["seed"]
    seat = vote["info"]["actor"]
    with closing(Host("train.json", job["pair"], "115", MODE, actor=actor)) as h:
        check(h.ask("opening", seed, seat) == vote["info"], "different live offer")
        return [simulate(h, seed, seat, r) for r in (False, True)]


def effect(vote, paths):
    check(
        len(paths) == 2 and vote["request"] and not vote["info"]["redraw"],
        "not a teacher keep",
    )
    y = [
        int("error" not in q["end"] and q["end"].get("winner") == vote["info"]["actor"])
        for q in paths
    ]
    return y[1] - y[0]


def summarize(votes, records):
    n = len(votes)
    check(
        n == 36 * 2 * COUNT
        and set(records) == {i for i, v in enumerate(votes) if v["request"]},
        "incomplete panel",
    )
    diffs = {k: np.zeros(n, dtype=int) for k in (*POLICIES, "teacher")}
    for i in range(n):
        v = votes[i]
        check(
            v["group"] == i // (COUNT * 2) and v["info"]["actor"] == i % 2,
            "unpaired seats",
        )
        for k in v["request"]:
            diffs[k][i] = effect(v, records[i]["paths"])
    sample = (
        np.random.default_rng(BOOT_SEED).integers(6, size=(12000, 6, 6))
        + 6 * np.arange(6)[None, :, None]
    )
    out = {}
    for k, control in [(k, "teacher") for k in POLICIES] + [
        ("text", "roles"),
        ("text", "permuted"),
    ]:
        d = diffs[k] - diffs[control]
        per = d.reshape(36, -1).sum(1)
        dist = per[sample].sum((1, 2)) / n
        out[k + "-" + control] = dict(
            games=n,
            distinct_offers=sum(
                (k in v["request"]) != (control in v["request"]) for v in votes
            ),
            gained=int((d > 0).sum()),
            lost=int((d < 0).sum()),
            net=int(d.sum()),
            rescued_deals=len({votes[i]["seed"] for i in np.flatnonzero(d > 0)}),
            gain=float(d.mean()),
            interval95=np.quantile(dist, [0.025, 0.975]).tolist(),
        )
    errors = [
        sum("error" in r["paths"][s]["end"] for r in records.values()) for s in range(2)
    ]
    return dict(
        played_pairs=len(records),
        errors=errors,
        replays=sum(2 * r["repeated"] for r in records.values()),
        cpu=sum(r["cpu"] for r in records.values()),
        contrasts=out,
    )


def cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.process_time() + r.ru_utime + r.ru_stime


def run(a, out, jobs, votes, limit=None):
    lock = digest(out / "votes/settings.json")
    cache = out / "pairs"
    cache.mkdir(exist_ok=True)
    seen = set()
    records = {}
    files = {}
    # Round robin across formats, without using scores or outcomes.
    todo = [i for i, v in enumerate(votes) if v["request"]]
    todo.sort(key=lambda i: (i % (12 * COUNT), i // (12 * COUNT)))
    for i in todo:
        v = votes[i]
        job = jobs[v["group"]]
        fmt = job["format"]
        f = cache / f"{i:04}.json.gz"
        if not f.exists():
            start = cpu()
            paths = both(a / "actor-open", job, v)
            repeated = fmt not in seen or bool(effect(v, paths))
            if repeated:
                check(
                    paths == both(a / "actor-public", job, v),
                    "independent path mismatch",
                )
            save(
                f,
                dict(
                    lock=lock,
                    index=i,
                    paths=paths,
                    repeated=repeated,
                    cpu=cpu() - start,
                ),
            )
        record = load(f)
        check(
            record["lock"] == lock
            and record["index"] == i
            and record["repeated"]
            == (fmt not in seen or bool(effect(v, record["paths"]))),
            "changed pair",
        )
        records[i] = record
        files[f.name] = digest(f)
        seen.add(fmt)
        print(
            "Pair", len(records), len(todo), i, fmt, round(record["cpu"], 3), flush=True
        )
        if limit is not None and len(records) >= limit:
            return
    check(digest(out / "votes/settings.json") == lock, "changed choices")
    result = summarize(votes, records)
    manifest(out / "comparison", dict(lock=lock, files=files, result=result))
    print(result)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    torch.set_num_threads(1)
    out, jobs = register(a)
    print("Plan", digest(out / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        votes = obtain(a, out, jobs, parameters(a))
        if "--offers-only" not in sys.argv:
            run(a, out, jobs, votes, 1 if "--one" in sys.argv else None)
