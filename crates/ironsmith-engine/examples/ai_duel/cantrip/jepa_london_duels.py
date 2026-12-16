"""Change only the first London decision of the archived resources player."""

from pathlib import Path
import json, time, sys
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import check, load
from jepa_match import Watch, TurnPlanner, play
from jepa_worlds import Host, MODE, manifest, save, fingerprint
from jepa_london import Opening, CUTOFF
from jepa_report import interval

HERE = Path(__file__).resolve().parent


class Redraw:
    """Wrap a fresh host only after an additional redraw has been justified."""

    def __init__(self, host, seat):
        check(seat in (0, 1), "wrong seat")
        self.host, self.seat, self.started = host, seat, False

    def ask(self, cmd, *args):
        if not self.started:
            check(
                cmd == "start" and len(args) == 2 and args[1] == 2,
                "must open with v115",
            )
            self.started = True
            return self.host.ask("start_opening", args[0], self.seat, True)
        check(
            cmd not in ("start", "start_opening", "opening", "start_segments"),
            "duplicate override",
        )
        return self.host.ask(cmd, *args)


def decision(encoder, lists, info, model):
    check(len(lists) == 2 and model["arm"] == "match", "bad lineup")
    s = info["actor"]
    return encoder.decide(info, lists[s], lists[1 - s], model)


def register(a):
    out = a / "london-dev"
    base = load(a / "resources/settings.json")
    cfg = base["cfg"]
    check(
        base["schedule"] == digest(a / "dev/settings.json")
        and cfg["profile"] == "resources"
        and cfg["value"] == "both"
        and cfg["condition"]
        and cfg["watch"]
        and not cfg["segments"]
        and cfg["budget"] == 64
        and cfg["margin"] == 0.029
        and cfg["actor_sha256"] == digest(a / "actor-public")
        and cfg["position_sha256"] == digest(a / "position.pt"),
        "unknown control",
    )
    for k, h in cfg["code_sha256"].items():
        check(digest(HERE / k) == h, "changed player " + k)
    old = load(a / "resources/audit.json")
    check(
        old["config"] == digest(a / "resources/settings.json")
        and old["native_replays"] == 95
        and old["outcomes"] == dict(wins=68, losses=27, errors=1),
        "unaudited baseline",
    )
    check(
        load(a / "london/settings.json")["actor"] == digest(a / "actor-open"),
        "wrong replay host",
    )
    train = load(a / "sevens/settings.json")
    for k, h in train["files"].items():
        check(digest(k) == h, "stale training asset")
    src = load(a / "london-study/settings.json")
    for k in ("jepa_london.py", "jepa_curve.py"):
        check(src["source"][k] == digest(HERE / k), "inconsistent features")
    files = {}
    jobs = load(a / "dev/settings.json")["games"]
    for i, deal in enumerate(jobs):
        check(deal["file"] == "train.json", "non-development inputs")
        for s in (0, 1):
            name = f"{i:03}-{s}.json.gz"
            p = a / "resources" / name
            rec = load(p)
            check(
                rec["seat"] == s
                and rec["matchup"] == deal
                and rec["seed"] == deal["seed"],
                "different control",
            )
            files[name] = digest(p)
    check(len(files) == 96, "missing control games")
    manifest(
        out,
        dict(
            source={
                k: digest(HERE / k)
                for k in (
                    "jepa_london_duels.py",
                    "test_jepa_london_duels.py",
                    "jepa_london.py",
                    "jepa_curve.py",
                    "jepa_report.py",
                    "jepa_frontier.py",
                )
            },
            study=digest(a / "london-study/settings.json"),
            baseline=digest(a / "resources/settings.json"),
            audit=digest(a / "resources/audit.json"),
            schedule=digest(a / "dev/settings.json"),
            files=files,
            actor=digest(a / "actor-public"),
            replay=digest(a / "actor-open"),
            arm="match",
            cutoff=CUTOFF,
            method="One fixed arm on 48 development deals in both seats. If it agrees on the first hand, reuse the audited control game. Otherwise play with the identical original resources pilot after the extra redraw. Independently replay each departure on actor-open. No result-dependent stopping, no inference memo and no future hand as input.",
            primary="Outright win difference versus the original resources policy, counting errors as nonwins. Resample both seats together. This development comparison cannot confirm a challenger.",
        ),
    )
    return out, cfg, jobs


def replay(a, deal, seat, info, record):
    host = Host(deal["file"], deal["pair"], "115", MODE, actor=a / "actor-open")
    try:
        check(
            host.ask("opening", deal["seed"], seat) == info, "different visible seven"
        )
        row = host.ask("start_opening", deal["seed"], seat, True)
        moves = {r["index"]: r for r in record["changes"]}
        check(len(moves) == len(record["changes"]), "two moves at one prompt")
        n = 0
        while "x" in row:
            if n == 1800:
                row = dict(error="prompt cap")
                break
            pick = row["base"]
            if n in moves:
                move = moves.pop(n)
                check(
                    row["actor"] == seat
                    and row["turn"] == move["turn"]
                    and row["ask"] == move["ask"]
                    and row["base"] == move["base"]
                    and fingerprint(row) == move["observation"],
                    "different decision",
                )
                pick = move["choice"]
                check(0 <= pick < bytes.fromhex(row["x"])[4], "illegal move")
            row = host.ask("play" if n else "finish", pick)
            n += 1
        check(
            not moves
            and n == record["prompts"]
            and all(
                row.get(k) == record["end"].get(k)
                for k in ("turn", "life", "winner", "error")
            ),
            "replay mismatch",
        )
        return dict(prompts=n, end=row)
    finally:
        host.close()


def summarize(cases):
    check(
        [(i, s) for i, s, _, _, _ in cases]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "incomplete duel schedule",
    )

    def win(end, seat):
        return int("error" not in end and end.get("winner") == seat)

    base = np.array([win(ref, s) for _, s, ref, _, _ in cases])
    new = np.array([win(end, s) for _, s, _, end, _ in cases])
    d = new - base
    return dict(
        games=len(cases),
        wins=int(new.sum()),
        baseline=int(base.sum()),
        errors=sum("error" in e for _, _, _, e, _ in cases),
        recovered=int(sum(d > 0)),
        lost=int(sum(d < 0)),
        changed=sum(bool(changed) for *_, changed in cases),
        score=interval(new.reshape(-1, 2).mean(1)),
        difference=interval(d.reshape(-1, 2).mean(1)),
    )


def execute(a, game, seat, expected, lists, encoder, model, planner):
    host = Host(game["file"], game["pair"], "115", MODE, actor=a / "actor-public")
    try:
        info = host.ask("opening", game["seed"], seat)
        check(info == expected and not info["redraw"], "different teacher choice")
        choice = decision(encoder, lists, info, model)
        check(choice["redraw"], "not a redraw")
        r = play(Redraw(Watch(host), seat), game["seed"], seat, planner.new(seat))
    finally:
        host.close()
    verified = replay(a, game, seat, expected, r)
    return dict(decision=choice, game=r, replay=verified)


def run(a, out, cfg, jobs):
    torch.set_num_threads(1)
    plan = digest(out / "settings.json")
    registration = load(out / "settings.json")
    results = load(a / "london-study/result.json")
    check(
        results["plan"] == registration["study"]
        and results["heads"] == digest(a / "london-study/heads/settings.json")
        and results["choices"] == digest(a / "london-study/choices/settings.json")
        and results["sevens"] == digest(a / "sevens/result.json"),
        "stale choice list",
    )
    model = load(a / "london-study/heads/settings.json")["heads"]["match"]
    locked = load(a / "london-study/choices/settings.json")["rows"]
    old = load(a / "london-study/settings.json")["inputs"]
    corpus = load(Path("train.json"))
    encoder = Opening(corpus["cards"])
    planner = TurnPlanner(a, cfg)
    cases = []
    checksums = {}
    study = digest(a / "london-study/result.json")
    for i, g in enumerate(jobs):
        ordered = g["pair"][::-1] if g["seed"] & 1 else g["pair"]
        decks = [corpus["decks"][n]["main"] for n in ordered]
        for s in (0, 1):
            name = f"{i:03}-{s}.json.gz"
            path = out / name
            opening = "redraw-effects/" + name
            check(old[opening] == digest(a / opening), "changed opening")
            info = load(a / opening)["info"]
            check(info["actor"] == s, "wrong owner")
            vote = decision(encoder, decks, info, model)
            expected = locked[2 * i + s]
            check(
                expected["deal"] == i
                and expected["seat"] == s
                and vote == expected["decisions"]["match"],
                "different recommendation",
            )
            changed = vote["redraw"] != info["redraw"]
            control = load(a / "resources" / name)["end"]
            if not path.exists():
                played = (
                    execute(a, g, s, info, decks, encoder, model, planner)
                    if changed
                    else None
                )
                save(
                    path,
                    dict(
                        plan=plan,
                        study=study,
                        control=registration["files"][name],
                        vote=vote,
                        played=played,
                    ),
                )
            entry = load(path)
            check(
                entry["plan"] == plan
                and entry["study"] == study
                and entry["control"] == registration["files"][name]
                and entry["vote"] == vote
                and bool(entry["played"]) == changed,
                "stale game",
            )
            if changed:
                q = entry["played"]
                actual = q["game"]["end"]
                check(
                    q["decision"] == vote
                    and q["game"]["seat"] == s
                    and q["game"]["seed"] == g["seed"]
                    and q["replay"]["prompts"] == q["game"]["prompts"]
                    and all(
                        actual.get(k) == q["replay"]["end"].get(k)
                        for k in ("turn", "life", "winner", "error")
                    ),
                    "bad replay",
                )
                print("Replayed additional redraw", i, s, flush=True)
            else:
                actual = control
            cases.append((i, s, control, actual, changed))
            checksums[name] = digest(path)
    summary = summarize(cases)
    check(
        summary["baseline"] == 68
        and summary["changed"] == results["development"]["arms"]["match"]["changes"],
        "wrong comparisons",
    )
    p = out / "result.tmp"
    p.write_text(
        json.dumps(dict(plan=plan, study=study, files=checksums, **summary), indent=2)
        + "\n"
    )
    p.replace(out / "result.json")
    print(summary)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    only = "--register-only" in sys.argv
    check(only or (a / "london-dev/settings.json").is_file(), "register first")
    out, cfg, jobs = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if not only:
        if "--follow" in sys.argv:
            while not (a / "london-study/result.json").exists():
                time.sleep(30)
        run(a, out, cfg, jobs)
