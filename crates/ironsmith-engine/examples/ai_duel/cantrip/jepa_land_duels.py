"""A single early payment exception to the archived resources search, against v115."""

from pathlib import Path
import sys, time, resource
import torch
import numpy as np
from jepa_frontier import check, load
from jepa_land_payment import evaluate
from jepa_features import digest
from jepa_match import CachedSearch, Watch, play, partial
from jepa_turn import TurnPlanner
from jepa_worlds import manifest, Host, MODE, save, fingerprint

HERE = Path(__file__).resolve().parent


def eligible(previous, base, ask, probe, index):
    return (
        not previous
        and base == 0
        and ask == "May"
        and probe is not None
        and probe["index"] == index
        and probe["ask"] == ask
        and probe["choices"] == [0, 1]
        and probe["chosen"] == base
    )


class Player:
    """Preserve the original search state and all decisions after the first deviation."""

    def __init__(self, pilot, texts):
        self.pilot = pilot
        self.texts = texts
        self.probes = pilot.probes
        self.cost = pilot.cost
        self.previous = False
        self.payment = None

    def done(self):
        return self.pilot.done()

    def decide(self, h, row, prev, index):
        move = self.pilot.decide(h, row, prev, index)
        p = self.probes[-1] if self.probes else None
        if move == row["base"] and eligible(
            self.previous, row["base"], row["ask"], p, index
        ):
            vote = evaluate(bytes.fromhex(row["x"]), row["actor"], self.texts)
            if vote and vote["choice"]:
                check(
                    self.pilot.pending is None and fingerprint(row) == p["observation"],
                    "stale payment",
                )
                self.payment = dict(
                    index=index, observation=fingerprint(row), vote=vote
                )
                move = 1
        self.previous |= move != row["base"]
        return move


def first(ref, control, texts):
    """Only probes reached without any earlier change can lead to a new trajectory."""
    first_change = min(
        (c["index"] for c in control["changes"]), default=control["prompts"]
    )
    for p in control["probes"]:
        j = p["index"]
        if j >= first_change:
            continue
        q = ref["rows"][j]
        check(
            q["actor"] == control["seat"]
            and q["base"] == p["choices"][0]
            and q["ask"] == p["ask"]
            and p["observation"] == fingerprint(q)
            and p["chosen"] == q["base"],
            "unmatched prefix",
        )
        if eligible(False, q["base"], q["ask"], p, j):
            vote = evaluate(bytes.fromhex(q["x"]), q["actor"], texts)
            if vote and vote["choice"]:
                return dict(index=j, observation=fingerprint(q), vote=vote)
    return None


def register(a):
    out = a / "land-dev"
    cfg = load(a / "resources-segments/settings.json")
    panel = load(a / "dev/settings.json")
    check(
        panel["split"] == "development"
        and len(panel["games"]) == 48
        and cfg["schedule"] == digest(a / "dev/settings.json")
        and all(digest(f) == h for f, h in panel["checksums"].items()),
        "wrong panel",
    )
    src = load(a / "land-payment/settings.json")
    check(
        all(digest(k) == h for k, h in src["native"].items())
        and digest(a / "v125/jepa_land_payment.py")
        == src["code"]["jepa_land_payment.py"],
        "policy changed",
    )
    cov = load(a / "land-payment/coverage/settings.json")
    check(
        all(digest(a / k) == h for k, h in cov["inputs"].items()), "changed reference"
    )
    c = cfg["cfg"]
    check(
        c["profile"] == "resources"
        and c["segments"]
        and c["memo"]
        and c["watch"]
        and c["actor_sha256"] == digest(a / "actor-segments")
        and c["position_sha256"] == digest(a / "position.pt")
        and all(digest(a / "v39" / k) == h for k, h in c["code_sha256"].items()),
        "wrong search",
    )
    check(
        all(
            digest(Path(sys.modules[m].__file__)) == c["code_sha256"][m + ".py"]
            for m in (
                "jepa_match",
                "jepa_turn",
                "jepa_features",
                "jepa_position",
                "jepa_worlds",
            )
        ),
        "wrong modules",
    )
    check(
        all(
            digest(Path(sys.modules[k[:-3]].__file__)) == src["dependencies"][k]
            for k in (
                "jepa_curve.py",
                "jepa_develop.py",
                "jepa_hand_context.py",
                "jepa_frontier.py",
            )
        ),
        "wrong source decoder",
    )
    db = load(Path("texts.json"))
    texts = [""] + [db.get(name, "") for name in load(Path("names.json"))]
    selected = {}
    for i, g in enumerate(panel["games"]):
        ref = load(a / f"dev/{i:03}.json.gz")
        check(ref["game"] == g and g["file"] == "train.json", "wrong reference")
        for s in (0, 1):
            k = f"{i:03}-{s}"
            d = load(a / f"resources-segments/{k}.json.gz")
            check(d["seat"] == s and d["matchup"] == g, "wrong seat")
            move = first(ref, d, texts)
            if move:
                selected[k] = move
    expected = {
        f"{r['deal']:03}-{r['seat']}"
        for r in cov["panel"]
        if r["vote"]["choice"]
        and r["control"]["status"] == "kept_after_probe"
        and r["base"] == 0
    }
    check(set(selected) == expected and len(selected) == 6, "wrong payment cases")
    manifest(
        out,
        dict(
            panel=cfg["schedule"],
            config=digest(a / "resources-segments/settings.json"),
            selected=selected,
            inputs={
                k: digest(a / k)
                for k in (
                    "land-payment/settings.json",
                    "land-payment/coverage/settings.json",
                    "uniform-recheck/settings.json",
                )
            },
            code={
                k: digest(HERE / k)
                for k in ("jepa_land_duels.py", "test_jepa_land_duels.py")
            },
            policy="Before the first departure from v115, a rejected No-to-Yes land payment probe can switch to Yes under the frozen rule. Once either search or this rule intervenes, keep the original search for the rest of the game.",
            measurement="Paired development wins on all 48 deals from both seats. Reuse the controller exactly where no policy change is possible. Repeat all changed trajectories using the original executable. Draws and errors score zero. Bootstrap 10000 whole deals.",
            seed=261228,
        ),
    )
    return out, panel["games"], c, texts, selected


def win(row):
    return int("error" not in row["end"] and row["end"]["winner"] == row["seat"])


def summary(rows):
    check(
        [(r["deal"], r["seat"]) for r in rows]
        == [(i, s) for i in range(48) for s in range(2)],
        "missing seats",
    )
    d = np.array([r["land"] - r["control"] for r in rows])
    b = np.random.default_rng(261228).integers(48, size=(10000, 48))
    changes = d.reshape(48, 2).mean(1)[b].mean(1)
    return dict(
        games=len(rows),
        wins={k: sum(r[k] for r in rows) for k in ("control", "land")},
        errors=sum(r["error"] for r in rows),
        replayed=sum(r["replay"] for r in rows),
        gained=int((d > 0).sum()),
        lost=int((d < 0).sum()),
        mean=float(d.mean()),
        interval95=np.quantile(changes, [0.025, 0.975]).tolist(),
    )


def cpu():
    stats = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.process_time() + stats.ru_utime + stats.ru_stime


def run(a, register_only):
    torch.set_num_threads(1)
    out, games, cfg, texts, selected = register(a)
    plan = digest(out / "settings.json")
    print("registered", plan, list(selected), flush=True)
    if register_only:
        return
    model = TurnPlanner(a, cfg)
    rows = []
    for i, g in enumerate(games):
        for s in (0, 1):
            key = f"{i:03}-{s}"
            control = load(a / f"resources-segments/{key}.json.gz")
            record = control
            h = None
            if key in selected:
                dest = out / (key + ".json.gz")
                if not dest.exists():
                    print("start", key, flush=True)
                    start = cpu()
                    ref = load(a / f"dev/{i:03}.json.gz")
                    host = Host(
                        g["file"], g["pair"], "115", MODE, actor=a / "actor-segments"
                    )
                    try:
                        driver = CachedSearch(
                            Watch(host, segments=True),
                            a
                            / "cache"
                            / cfg["actor_sha256"]
                            / digest(a / "dev/settings.json")
                            / key,
                        )
                        player = Player(model.new(s), texts)
                        d = play(driver, g["seed"], s, player, ref)
                        check(
                            player.payment == selected[key]
                            and d["changes"][0]["index"] == player.payment["index"],
                            "different first change",
                        )
                    finally:
                        host.close()
                    replay = (
                        partial(g, d, len(d["changes"]))
                        if "error" not in d["end"]
                        else None
                    )
                    if replay is not None:
                        check(
                            replay.get("winner") == d["end"].get("winner")
                            and "error" not in replay,
                            "bad replay",
                        )
                    d.update(
                        plan=plan,
                        matchup=g,
                        payment=player.payment,
                        replay=replay,
                        cpu=cpu() - start,
                        hits=driver.hits,
                    )
                    save(dest, d)
                record = load(dest)
                h = digest(dest)
                check(
                    record["plan"] == plan
                    and record["matchup"] == g
                    and record["seat"] == s
                    and record["payment"] == selected[key]
                    and (
                        "error" in record["end"]
                        or (
                            record["replay"]
                            and all(
                                record["end"].get(k) == record["replay"].get(k)
                                for k in ("winner", "turn", "life")
                            )
                        )
                    ),
                    "invalid result",
                )
                print("verified", key, round(record["cpu"], 2), flush=True)
            rows.append(
                dict(
                    deal=i,
                    seat=s,
                    control=win(control),
                    land=win(record),
                    error="error" in record["end"],
                    replay=bool(h and record["replay"] is not None),
                    record=h,
                )
            )
    check(
        register(a)[4] == selected and digest(out / "settings.json") == plan,
        "changing schedule",
    )
    info = summary(rows)
    check(info["wins"]["control"] == 67, "different baseline")
    manifest(out / "comparison", dict(plan=plan, rows=rows, summary=info))
    print(info)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
