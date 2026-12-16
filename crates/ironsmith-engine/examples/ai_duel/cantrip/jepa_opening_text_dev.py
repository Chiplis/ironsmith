"""Exploratory London comparison against v115 on development deals only."""

from pathlib import Path
import sys
import numpy as np
import torch
from jepa_london_duels import (
    register as original,
    replay,
    summarize,
    Redraw,
    Watch,
    Host,
    TurnPlanner,
    MODE,
    play,
)
from jepa_features import digest
from jepa_frontier import load, check
from jepa_london import Opening, CUTOFF
from jepa_opening_cards import Model, ARMS
from jepa_transformer import text_table
from jepa_worlds import manifest, save

HERE = Path(__file__).resolve().parent


def decide(model, heads, encoder, roles, info, lists):
    check(len(lists) == 2 and info["actor"] in (0, 1), "bad lineup")
    s = info["actor"]
    prior = encoder.encode(info, lists[s], lists[1 - s])["roles"] @ roles
    score = model.predict([(info, lists[s])], np.array([prior]), heads)
    return {k: float(v[0]) for k, v in score.items()}


def check_game(data, seed, s):
    g = data["game"]
    r = data["replay"]
    check(
        g["seed"] == seed
        and g["seat"] == s
        and r["prompts"] == g["prompts"]
        and all(
            g["end"].get(k) == r["end"].get(k)
            for k in ("winner", "turn", "life", "error")
        ),
        "failed replay",
    )
    return g["end"]


def register(a):
    base, cfg, jobs = original(a)
    path = a / "opening-cards"
    inp = load(path / "settings.json")
    for f, h in inp["external"].items():
        check(digest(f) == h, "changed assets")
    for f, h in inp["inputs"].items():
        check(digest(a / f) == h, "changed archive")
    check(
        digest(a / "v133/jepa_opening_cards.py")
        == inp["source"]["jepa_opening_cards.py"]
        and all(digest(a / f"v88/{k}.py") == h for k, h in inp["deps"].items()),
        "wrong imports",
    )
    check(
        all(
            digest(sys.modules[k].__file__) == h
            for k, h in inp["deps"].items()
            if k in sys.modules
        ),
        "module drift",
    )
    ref = load(base / "result.json")
    votes = load(path / "dev/settings.json")
    check(
        digest(base / "settings.json") == ref["plan"]
        and ref["baseline"] == 68
        and ref["changed"] == 2
        and ref["wins"] == 68,
        "unverified reference",
    )
    fit = load(path / "fit/settings.json")
    check(
        votes["plan"] == fit["plan"] == digest(path / "settings.json")
        and votes["heads"] == digest(path / "fit/settings.json")
        and votes["schedule"] == digest(a / "dev/settings.json"),
        "wrong arms",
    )
    src = load(Path("train.json"))
    decks = src["decks"]
    model = Model(
        load(Path("names.json")),
        text_table()[1:],
        [decks[j]["main"] for j in fit["lists"]],
    )
    heads = {k: np.array(fit["heads"][k]) for k in ARMS}
    roles = np.array(
        load(a / "london-study/heads/settings.json")["heads"]["roles"]["weights"]
    )
    encoder = Opening(src["cards"])
    offers = []
    extra = []
    prior = []
    for i, game in enumerate(jobs):
        lists = [decks[game["pair"][s ^ (game["seed"] & 1)]]["main"] for s in (0, 1)]
        for s in range(2):
            n = 2 * i + s
            file = f"{i:03}-{s}.json.gz"
            f = "london/" + file
            check(
                digest(a / f) == votes["hands"][f]
                and digest(base / file) == ref["files"][file],
                "changed evidence",
            )
            info = {
                k: v
                for k, v in load(a / f)["probe"].items()
                if k in ("hand", "redraw", "actor")
            }
            check(info["actor"] == s, "wrong opening seat")
            scores = decide(model, heads, encoder, roles, info, lists)
            check(
                all(abs(votes["scores"][k][n] - v) < 1e-10 for k, v in scores.items()),
                "changed vote",
            )
            offers.append((info, lists, scores))
            if load(base / file)["played"]:
                prior.append(n)
            if scores["text"] < CUTOFF:
                extra.append(n)
    out = a / "opening-text-dev"
    manifest(
        out,
        dict(
            teacher=digest("v115.json"),
            actor=digest("actor"),
            plan=digest(path / "settings.json"),
            fit=votes["heads"],
            votes=digest(path / "dev/settings.json"),
            control=digest(base / "settings.json"),
            earlier=digest(base / "result.json"),
            source={
                k: digest(HERE / k)
                for k in ("jepa_opening_text_dev.py", "test_jepa_opening_text_dev.py")
            },
            extra=extra,
            reuse=sorted(set(extra) & set(prior)),
            new=sorted(set(extra) - set(prior)),
            method="Exploratory follow-up chosen by ranking loss. Request a first redraw only for the text arm below -0.15. All later actions use frozen resources search. Reuse the identical opening and search when possible. Count all 96 development games and resample both seats of each deal.",
        ),
    )
    return out, cfg, jobs, offers, (model, heads, encoder, roles)


def run(a, out, cfg, jobs, offers, model_args):
    settings = load(out / "settings.json")
    plan = digest(out / "settings.json")
    planner = TurnPlanner(a, cfg)
    rows = []
    files = {}
    for i, g in enumerate(jobs):
        for s in range(2):
            n = 2 * i + s
            info, lists, scores = offers[n]
            file = f"{i:03}-{s}.json.gz"
            control = load(a / "resources" / file)["end"]
            end = control
            if n in settings["extra"]:
                check(
                    not info["redraw"] and scores["text"] < CUTOFF, "unnecessary redraw"
                )
                if n in settings["reuse"]:
                    src = a / "london-dev" / file
                    prior = load(src)
                    check(
                        prior["vote"]["redraw"]
                        and prior["played"]["decision"] == prior["vote"],
                        "different opening",
                    )
                    d = prior["played"]
                else:
                    src = out / file
                    if not src.exists():
                        print("Playing", file, flush=True)
                        host = Host(
                            g["file"], g["pair"], "115", MODE, actor=a / "actor-public"
                        )
                        try:
                            visible = host.ask("opening", g["seed"], s)
                            check(
                                visible == info
                                and decide(*model_args, visible, lists) == scores,
                                "live opening mismatch",
                            )
                            data = play(
                                Redraw(Watch(host), s), g["seed"], s, planner.new(s)
                            )
                        finally:
                            host.close()
                        proof = replay(a, g, s, info, data)
                        save(
                            src,
                            dict(
                                plan=plan,
                                game=data,
                                replay=proof,
                                info=info,
                                scores=scores,
                            ),
                        )
                    d = load(src)
                    check(
                        d["plan"] == plan
                        and d["info"] == info
                        and d["scores"] == scores,
                        "stale result",
                    )
                end = check_game(d, g["seed"], s)
                files[str(src.relative_to(a))] = digest(src)
            rows.append((i, s, control, end, n in settings["extra"]))
    stats = summarize(rows)
    check(
        stats["baseline"] == 68
        and stats["changed"] == len(files) == len(settings["extra"]),
        "missing game",
    )
    manifest(out / "comparison", dict(plan=plan, files=files, summary=stats))
    print(stats)


if __name__ == "__main__":
    torch.set_num_threads(1)
    a = Path(sys.argv[1])
    params = register(a)
    print("Registered", digest(params[0] / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        run(a, *params)
