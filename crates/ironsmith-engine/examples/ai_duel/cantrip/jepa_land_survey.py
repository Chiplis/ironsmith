"""Lock a policy and its predictions before comparing the stored paired continuations."""

from pathlib import Path
from collections import Counter
import hashlib, json, sys
import numpy as np
from jepa_features import digest
from jepa_frontier import load, check
from jepa_deltas import jobs
from jepa_land_payment import evaluate
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
TRAIN = [*range(38), *range(50, 87)]
SURVEY = list(range(16))


def register(a):
    out = a / "land-payment"
    names = [""] + load(Path("names.json"))
    db = load(Path("texts.json"))
    texts = [db.get(n, "") for n in names]
    raw = a / "card-games-0/settings.json"
    packed = a / "card-data-0/settings.json"
    bulk = a / "bulk-data-1/settings.json"
    cfg = load(bulk)
    plan = jobs(0)
    check(
        cfg["plan"] == jobs(1)
        and cfg["batch"] == 1
        and all(digest(f) == v for f, v in cfg["files"].items()),
        "different teacher survey",
    )
    check(
        load(packed)
        == dict(source=digest(raw), packer=digest(a / "v90/jepa_card_data.py"))
        and load(raw)["batch"] == 0
        and load(raw)["reference"] == digest(a / "boundaries/settings.json")
        and load(a / "boundaries/settings.json")["jobs"] == plan,
        "wrong source",
    )
    held = {
        tuple(sorted(j["pair"]))
        for i, j in enumerate(plan)
        if 38 <= i // 8 < 49 or 88 <= i // 8
    }
    selected = {tuple(sorted(j["pair"])) for i, j in enumerate(plan) if i // 8 in TRAIN}
    check(
        len(selected) == 304 and len(plan) == 792 and selected.isdisjoint(held)
        and set(TRAIN).isdisjoint({49, 87}),
        "training overlap",
    )
    manifest(
        out,
        dict(
            source={
                str(f.relative_to(a)): digest(f)
                for f in [packed, raw, bulk, a / "boundaries/settings.json"]
            },
            code={
                k: digest(HERE / k)
                for k in (
                    "jepa_land_payment.py",
                    "jepa_land_survey.py",
                    "test_jepa_land_payment.py",
                )
            },
            dependencies={
                k: digest(a / "v90" / k)
                for k in (
                    "jepa_features.py",
                    "jepa_deltas.py",
                    "jepa_card_data.py",
                    "jepa_boundaries.py",
                    "jepa_curve.py",
                    "jepa_develop.py",
                    "jepa_frontier.py",
                    "jepa_hand_context.py",
                    "jepa_worlds.py",
                )
            },
            native={
                f: digest(f)
                for f in (
                    "actor",
                    "v115.json",
                    "names.json",
                    "texts.json",
                    "train.json",
                )
            },
            train=TRAIN,
            survey=SURVEY,
            rule="Pay two life from at least seven during an own main phase with no visible stack when adding the land increases the maximum printed mana value deployable across one or two permanent spells in hand. A public heuristic. Actual casting legality stays with the engine.",
            measure="Training diagnostic. Only successfully completed, already collected single-change pairs at the observed land payment. Include every such pair and keep v115 for later choices. Primary difference in outright win credit of the conditional policy against declining. Also compare paying every time. Bootstrap 10000 samples of unordered matchups jointly across deck orders. Treat draws as nonwins. Assess whether a cast was proposed that turn after payment.",
            scope="Bulk training shards 0 through 15 supplied the initial hypothesis. Use them for descriptive counts, with compact dataset deduplication. No raw test or confirmation inputs. No selection by winner. The resulting conditional votes must be recorded before joining to outcomes.",
            seed=261225,
        ),
    )
    return out, plan, cfg["plan"], texts


def inspect_shard(path, i, paired, texts, schedule):
    with np.load(path, allow_pickle=False) as d:
        # Avoid materializing any future label in an input passed to the policy.
        meta = json.loads(str(d["meta"]))
        b, o = d["blob"], d["offsets"]
        e = d["examples"]
        j = np.flatnonzero((e["base"] >= 0) & ((e["action"] != e["base"]) == paired))
        if paired:
            check(
                len(j) == meta["counts"].get("pairs", 0) and len(meta["hashes"]) == 8,
                "corrupt branch archive",
            )
        else:
            check(
                meta["hashes"] == [digest(path.parent / "settings.json"), str(i)]
                and not meta["counts"].get("pairs"),
                "wrong survey shard",
            )
        state = e["state"][j]
        off = o[state]
        # Compact schema 4. The game token stores the ask at category four.
        check((b[off] == 4).all() and (b[off + 5] == 0).all(), "wrong encoding")
        at = off + 6 + (b[off + 4].astype(np.int64) + 7) // 8
        j = j[(b[at + 7] == 10) & (b[at + 15] != 255)]
        group = {s: k for k in range(8 * i, 8 * i + 8) for s in schedule[k]["seeds"]}
        result = []
        for idx in j:
            row = e[idx]
            state = int(row["state"])
            raw = b[o[state] : o[state + 1]].tobytes()
            s = int(row["seat"])
            vote = evaluate(raw, s, texts)
            if vote is None:
                continue
            seed = int(row["deal"])
            base = int(row["base"]) - raw[3]
            check(
                base in (0, 1)
                and (not paired or int(row["action"]) - raw[3] == 1 - base),
                "invalid pair",
            )
            result.append(
                dict(
                    shard=i,
                    job=group[seed],
                    index=int(idx),
                    turn=int(row["turn"]),
                    seat=s,
                    seed=seed,
                    base=base,
                    observation=hashlib.sha256(raw).hexdigest(),
                    vote=vote,
                )
            )
        return result, meta["hashes"]


def total(rows):
    return dict(
        prompts=len(rows),
        games=len({r["seed"] for r in rows}),
        matchups=len({r["job"] % 396 for r in rows}),
        base_yes=sum(r["base"] for r in rows),
        conditional_yes=sum(r["vote"]["choice"] for r in rows),
        extra_spell=sum(bool(r["vote"]["unlocked"]) for r in rows),
        by_card=dict(Counter(str(r["vote"]["card"]) for r in rows)),
    )


def run(a):
    out, plan, bulk, texts = register(a)
    panel = {}
    for paired, subdir, shards, sch in (
        (False, "bulk-data-1", SURVEY, bulk),
        (True, "card-data-0", TRAIN, plan),
    ):
        rows = []
        files = {}
        source = {}
        for i in shards:
            path = a / subdir / f"{i:03}.npz"
            new, hashes = inspect_shard(path, i, paired, texts, sch)
            rows.extend(new)
            if paired:
                for r in new:
                    source[str(r["job"])] = hashes[r["job"] % 8]
            with path.open("rb") as stream:
                files[path.name] = hashlib.file_digest(stream, "sha256").hexdigest()
            if i % 10 == 0:
                print(subdir, i, len(rows), flush=True)
        check(
            (
                len(set((r["seed"], r["turn"]) for r in rows)) == len(rows)
                if paired
                else True
            ),
            "duplicate pair",
        )
        panel[subdir] = dict(votes=rows, raw=source, files=files, counts=total(rows))
        print(subdir, total(rows), flush=True)
    manifest(out / "votes", dict(plan=digest(out / "settings.json"), **panel))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
