"""Locate observable two-option prompts immediately after a spell with Phyrexian mana."""

from pathlib import Path
from collections import Counter
import sys, re, hashlib
from jepa_frontier import check, load
from jepa_worlds import manifest, read, fingerprint
from jepa_features import digest
from jepa_deltas import jobs, menu
from jepa_boundaries import check as align
from jepa_recurrence import priority
from jepa_trick_coverage import visible

HERE = Path(__file__).resolve().parent
CAP = 12
SEED = 261220


def cost(text):
    lines = text.splitlines()
    return bool(
        lines
        and lines[0].startswith("Mana cost: ")
        and len(re.findall(r"\{[WUBRG]/P\}", lines[0])) == 1
    )


def candidate(rows, j, s, ids):
    if j + 1 >= len(rows):
        return None
    r, q = rows[j : j + 2]
    if (
        r["actor"] != s
        or q["actor"] != s
        or r["turn"] != q["turn"]
        or r["ask"] != "Priority"
        or q["ask"] != "ChooseModes"
        or menu(q) != 2
    ):
        return None
    moves, phase, reply = priority(r)
    kind, card = moves[r["base"]]
    if kind != "cast" or card not in ids:
        return None
    info = visible(r)
    if info["hand"][card] <= 0:
        return None
    check(info["cast"] == card and info["phase"] == phase, "wrong card")
    return dict(
        index=j + 1,
        turn=r["turn"],
        cast=fingerprint(r),
        mode=fingerprint(q),
        base=q["base"],
        alt=1 - q["base"],
        card=card,
        phase=phase,
        opposed=reply,
        copies=info["hand"][card],
    )


def ordered(cases):
    def rank(c):
        key = f"{SEED}/{c['seed']}/{c['seat']}/{c['index']}/{c['card']}"
        return hashlib.sha256(key.encode()).hexdigest()

    counter = Counter()
    selected = []
    for c in sorted(cases, key=rank):
        if counter[c["card"]] < CAP:
            selected.append(c)
            counter[c["card"]] += 1
    return selected


def setup(a):
    inputs = [
        "card-games-0/settings.json",
        "boundaries/settings.json",
        "v120/jepa_trick_coverage.py",
        "v90/jepa_recurrence.py",
        "v90/jepa_hand_context.py",
        "v90/jepa_features.py",
        "v90/jepa_deltas.py",
        "v90/jepa_boundaries.py",
        "v90/jepa_worlds.py",
        "v90/search.py",
    ]
    cfg = load(a / inputs[0])
    todo = jobs(0)
    check(
        cfg["batch"] == 0
        and cfg["reference"] == digest(a / inputs[1])
        and todo == load(a / inputs[1])["jobs"],
        "unexpected schedule",
    )
    names = [""] + load(Path("names.json"))
    texts = load(Path("texts.json"))
    corpus = load(Path("train.json"))["decks"]
    ids = {i for i, name in enumerate(names) if cost(texts.get(name, ""))}
    permitted = {
        i
        for i, d in enumerate(corpus)
        if d["split"] == "train" and any(names[t] in d["main"] for t in ids)
    }
    tasks = {
        i: j for i, j in enumerate(todo[:192]) if permitted.intersection(j["pair"])
    }
    inputs += [f"card-games-0/{i:04}.json.gz" for i in tasks]
    folder = a / "cost-choices"
    manifest(
        folder,
        dict(
            source={k: digest(a / k) for k in inputs},
            native={
                k: digest(k)
                for k in (
                    "actor",
                    "v115.json",
                    "names.json",
                    "texts.json",
                    "train.json",
                )
            },
            code={
                k: digest(HERE / k)
                for k in ("jepa_cost_choices.py", "test_jepa_cost_choices.py")
            },
            seed=SEED,
            cap=CAP,
            schedule=list(tasks),
            scope="Diagnostic on training matchups 0 to 191, both deck orders through seed parity. First qualifying two-option mode per seat, deal and named spell cast from hand. No selection by result. Motivated by earlier visible training traces.",
            measure="Use common v115 prefix, flip only that option and let v115 continue. Compare the number of copies remaining and the life difference at the next same-turn priority prompt for this seat. Tabulate missing observations separately. Does not measure game wins or prove spell resolution.",
        ),
    )
    return folder, tasks, ids, permitted


def scan(a):
    folder, tasks, ids, permitted = setup(a)
    cases = []
    errors = 0
    for i, j in tasks.items():
        games = read(a / f"card-games-0/{i:04}.json.gz")
        for pos, (g, seed) in enumerate(zip(games, j["seeds"], strict=True)):
            align(g, j, seed)
            if "error" in g["end"]:
                errors += 1
                continue
            seen = set()
            for idx, r in enumerate(g["rows"]):
                s = r["actor"]
                if j["pair"][s ^ (seed & 1)] not in permitted:
                    continue
                info = candidate(g["rows"], idx, s, ids)
                if not info or (s, info["card"]) in seen:
                    continue
                seen.add((s, info["card"]))
                cases.append(
                    dict(**info, job=i, position=pos, seat=s, pair=j["pair"], seed=seed)
                )
    selected = ordered(cases)
    manifest(
        folder / "cases",
        dict(
            plan=digest(folder / "settings.json"),
            cases=cases,
            selected=selected,
            teacher_errors=errors,
        ),
    )
    names = [""] + load(Path("names.json"))
    for subset in (cases, selected):
        print(len(subset), Counter((names[c["card"]], c["base"]) for c in subset))


if __name__ == "__main__":
    scan(Path(sys.argv[1]))
