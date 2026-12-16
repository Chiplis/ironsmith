"""Compare the frozen identity review against the resource player in complete games."""

from pathlib import Path
import argparse, json, sys
from collections import Counter

import numpy as np
import torch

from jepa_campaign_report import audit
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_game import prior
from jepa_hand_text_live import Corrected
from jepa_identity_review import Review, BUDGET, WIDTH, START
from jepa_path_player import MARGIN, FLOOR, DEPTH
from jepa_report import interval
from jepa_spare_duels import Live, game_run, replay, register as base, win
from jepa_turn import TurnPlanner
from jepa_views import Views
from jepa_wide_duels import cpu
from jepa_worlds import manifest, read, save

HERE = Path(__file__).resolve().parent
SOURCES = (
    "jepa_identity_review.py",
    "jepa_identity_duels.py",
    "test_jepa_identity_review.py",
)
INPUTS = (
    "identity-panel/result.json",
    "identity-panel/votes/settings.json",
    "hand-transfer/lookup.pt",
    "hand-transfer/freeze/settings.json",
    "hand-transfer/settings.json",
    "spare-dev/settings.json",
    "v111/jepa_hand_text_live.py",
    "v108/jepa_order_player.py",
    "resources-segments/audit.json",
    "resources-segments/result.json",
)


def setup(a, out):
    check((a / "spare-dev/settings.json").is_file(), "missing baseline")
    panel, cfg, weights = base(a, a / "spare-dev")
    library = load(a / "spare-dev/settings.json")["source"]
    files = {k: digest(a / k) for k in INPUTS}
    code = {k: digest(HERE / k) for k in SOURCES}
    for k in INPUTS:
        if k.endswith(".py"):
            library[Path(k).name] = files[k]
    for name, mod in tuple(sys.modules.items()):
        if name + ".py" in library:
            check(
                digest(mod.__file__) == library[name + ".py"], "unfrozen import " + name
            )
    control = load(a / "spare-dev/settings.json")["control_games"]
    info = load(a / "hand-transfer/freeze/settings.json")
    r = load(a / "identity-panel/result.json")
    check(
        info["weights"] == files["hand-transfer/lookup.pt"]
        and info["plan"] == files["hand-transfer/settings.json"]
        and r["votes"] == files["identity-panel/votes/settings.json"]
        and len(control) == 96
        and all(digest(k) == v for k, v in panel["checksums"].items()),
        "wrong training source or controls",
    )
    refs = {f.name: digest(f) for f in sorted((a / "dev").glob("???.json.gz"))}
    check(
        len(refs) == 48 and len({g["format"] for g in panel["games"]}) == 6,
        "different development games",
    )
    manifest(
        out,
        dict(
            inputs=files,
            source=code,
            refs=refs,
            control=control,
            schedule=digest(a / "dev/settings.json"),
            games=96,
            width=WIDTH,
            limits=BUDGET,
            start=START,
            depth=DEPTH,
            margin=MARGIN,
            floor=FLOOR,
            draws=2,
            attempts=4,
            primary="Change in outright wins against v115 over resources-segments across both seats on 48 development deals. Count errors and draws as nonwins. Resample deals together with both seats 10000 times.",
            policy="Keep accepted resource actions and pending plans. For a declined land, compare other land names. From turn five also compare nonmana activations when v115 and the resource player would both pass at this prompt. At most one comparison per turn and role. Four-turn public history and card-specific log rate adjustments for hidden draws. Symmetric five-turn rule.",
            scope="The two classes were chosen after examining training results. The development panel has been reused. No validation or confirmation games. This tests the complete intervention, not the incremental value of identity correction.",
            verification="Replay each complete trajectory in the independent v115 engine. Recompute every prior and move on the stored simulation evidence. Require identical actions to the control through the first extra change.",
        ),
    )
    return panel, cfg, weights, info


def summarize(rows):
    check(
        [(r["deal"], r["seat"]) for r in rows]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "incomplete paired panel",
    )
    check(
        all(r["format"] == rows[j ^ 1]["format"] for j, r in enumerate(rows)),
        "different formats",
    )
    score = {}
    outcomes = {}
    for m in ("control", "review"):
        values = np.array([r[m]["win"] for r in rows], int)
        check(
            np.isin(values, [0, 1]).all()
            and all(not r[m]["error"] or not r[m]["win"] for r in rows),
            "invalid result",
        )
        score[m] = values
        outcomes[m] = dict(
            wins=int(values.sum()),
            errors=sum(r[m]["error"] for r in rows),
            rate=interval(values.reshape(-1, 2).mean(1)),
        )
    change = score["review"] - score["control"]
    return dict(
        outcomes=outcomes,
        primary=dict(
            gained=int((change > 0).sum()),
            lost=int((change < 0).sum()),
            net=int(change.sum()),
            **interval(change.reshape(-1, 2).mean(1)),
        ),
        spent=dict(sum((Counter(r["spent"]) for r in rows), Counter())),
        combined_cpu=sum(r["cpu"] + r["replay_cpu"] for r in rows),
        games=rows,
    )


def run(a, register_only):
    torch.set_num_threads(1)
    out = a / "identity-duels"
    check(register_only or (out / "settings.json").is_file(), "register first")
    panel, cfg, weights, info = setup(a, out)
    plan = digest(out / "settings.json")
    if register_only:
        return
    model = TurnPlanner(a, cfg)
    ck = torch.load(
        a / "hand-transfer/lookup.pt", map_location="cpu", weights_only=True
    )
    check(ck["plan"] == info["plan"], "wrong identity weights")
    sampler = Corrected(prior(a, cfg).net, ck["lookup"])
    encoder = Views(a)
    verified = out / "verified"
    verified.mkdir(exist_ok=True)
    rows = []
    for i, g in enumerate(panel["games"]):
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "different deal")
        for seat in (0, 1):
            tag = f"{i:03}-{seat}"
            f = tag + ".json.gz"
            control = read(a / "resources-segments" / f)
            audit(control, g, seat)
            dest = out / f
            proof = verified / (tag + ".json")
            if not dest.exists():
                print("start", tag, flush=True)
                t = cpu()
                folder = (
                    a
                    / "cache"
                    / cfg["actor_sha256"]
                    / digest(a / "dev/settings.json")
                    / tag
                )
                host = Live(a, g, folder, encoder)
                try:
                    d = game_run(
                        host, g, seat, Review(model.new(seat), sampler, weights), ref
                    )
                finally:
                    host.close()
                d.update(
                    tape=host.tape,
                    hits=host.main.hits,
                    cpu=round(cpu() - t, 5),
                    plan=plan,
                )
                save(dest, d)
            d = read(dest)
            check(
                d["plan"] == plan and d["matchup"] == g and d["seat"] == seat,
                "wrong run",
            )
            h = digest(dest)
            if not proof.exists():
                evidence = replay(
                    g, seat, d, Review(model.new(seat), sampler, weights), ref, control
                )
                tmp = proof.with_suffix(".tmp")
                tmp.write_text(
                    json.dumps(dict(plan=plan, game=h, **evidence), indent=2)
                )
                tmp.replace(proof)
            ok = load(proof)
            check(
                ok["game"] == h
                and ok["plan"] == plan
                and ok["prompts"] == d["prompts"]
                and ok["end"] == d["end"],
                "wrong replay",
            )

            def result(game):
                return dict(win=win(game), error="error" in game["end"])

            rows.append(
                dict(
                    deal=i,
                    seat=seat,
                    format=g["format"],
                    review=result(d),
                    control=result(control),
                    proof=digest(proof),
                    menus=len(d["extra"]),
                    spent=d["spent"],
                    cpu=d["cpu"],
                    replay_cpu=ok["cpu"],
                )
            )
            print("verified", tag, d["spent"], d["cpu"], ok["cpu"], flush=True)
    summary = summarize(rows)
    manifest(out / "comparison", dict(plan=plan, **summary))
    print(summary["primary"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("run", type=Path)
    parser.add_argument("--register-only", action="store_true")
    args = parser.parse_args()
    run(args.run, args.register_only)
