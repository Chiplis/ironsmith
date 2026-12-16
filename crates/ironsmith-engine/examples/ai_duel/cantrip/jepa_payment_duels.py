"""One early replacement at a payment prompt, with the archived v39 search continuing."""

from pathlib import Path
import sys, torch
from jepa_land_duels import (
    Player as LandPlayer,
    register as land_plan,
    summary,
    win,
    TurnPlanner,
    CachedSearch,
    Watch,
    Host,
    play,
    MODE,
    partial,
    cpu,
)
from jepa_cost_gate import decision, relevant
from jepa_worlds import save, manifest, fingerprint
from jepa_frontier import load, check, digest
from jepa_features import unpack

HERE = Path(__file__).resolve().parent


def extra(prev, row, probe, index, texts, ids):
    if (
        prev is None
        or row["ask"] != "ChooseModes"
        or prev["ask"] != "Priority"
        or prev["actor"] != row["actor"]
    ):
        return None
    if (
        probe is None
        or probe["index"] != index
        or probe["ask"] != row["ask"]
        or probe["choices"] != [0, 1]
        or probe["chosen"] != row["base"]
        or row["base"]
    ):
        return None
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    life = [round(float(x) * 16) for x in d["nums"][0, 1:3, 0]]
    check("life" not in row or row["life"] == life, "life mismatch")
    v = decision(prev, dict(row, life=life), texts, ids)
    if v and v["choice"]:
        check(v["mode"] == probe["observation"] == fingerprint(row), "wrong mode")
        return dict(index=index, observation=v["mode"], vote=v)
    return None


class Combined(LandPlayer):
    def __init__(self, pilot, texts, ids):
        super().__init__(pilot, texts)
        self.ids = ids

    def decide(self, h, row, prev, index):
        move = super().decide(h, row, prev, index)
        if not self.previous:
            payment = extra(
                prev,
                row,
                self.probes[-1] if self.probes else None,
                index,
                self.texts,
                self.ids,
            )
            if payment:
                check(self.pilot.pending is None, "cannot change a pending action")
                self.payment = payment
                self.previous = True
                return 1
        return move


def route(land, spell):
    if land is None and spell is None:
        return "control"
    if land is None:
        return "spell"
    if spell is None:
        return "land"
    check(land["index"] != spell["index"], "different payment types at one prompt")
    return "land" if land["index"] < spell["index"] else "spell"


def register(a):
    folder, games, cfg, texts, lands = land_plan(a)
    expected = load(folder / "settings.json")
    check(
        expected["selected"] == lands
        and all(digest(a / "v128" / k) == h for k, h in expected["code"].items()),
        "changed land policy",
    )
    gate = load(a / "cost-gate/settings.json")
    for k, h in gate["code"].items():
        check(digest(a / "v124" / k) == h, "changed payment gate")
    ids = {i for i, t in enumerate(texts) if relevant(t)}
    choices = {}
    routes = {}
    for i, g in enumerate(games):
        ref = load(a / f"dev/{i:03}.json.gz")["rows"]
        for s in (0, 1):
            key = f"{i:03}-{s}"
            d = load(a / f"resources-segments/{key}.json.gz")
            cutoff = min((r["index"] for r in d["changes"]), default=d["prompts"])
            candidate = None
            for p in d["probes"]:
                j = p["index"]
                if j >= cutoff or p["ask"] != "ChooseModes" or j == 0:
                    continue
                check(
                    ref[j]["actor"] == s and p["observation"] == fingerprint(ref[j]),
                    "wrong prefix",
                )
                candidate = extra(ref[j - 1], ref[j], p, j, texts, ids)
                if candidate:
                    choices[key] = candidate
                    break
            routes[key] = route(lands.get(key), candidate)
    out = a / "payment-dev"
    manifest(
        out,
        dict(
            panel=expected["panel"],
            control=expected["config"],
            land=digest(folder / "settings.json"),
            gate=digest(a / "cost-gate/settings.json"),
            code={
                k: digest(HERE / k)
                for k in ("jepa_payment_duels.py", "test_jepa_payment_duels.py")
            },
            routes=routes,
            spells=choices,
            scope="Only the first departure from v115 can be changed. While search keeps v115, accept the first paying proposal of either the locked land rule or the locked Phyrexian rule on a matching two-choice search probe. Resume the same controller after any departure. Reuse land-only play exactly if that rule fired first, and original search if neither fired.",
            primary="Outright wins against v115 minus the original control on all 48 development deals, paired by deal with both seats, errors and draws score zero. Also compare the land-only experiment. No validation or confirmation games.",
            bootstrap="10000 deal draws, same seed 261228 as land-only.",
            seed=261228,
        ),
    )
    return out, games, cfg, texts, ids, routes, choices


def new_games(a, out, games, cfg, texts, ids, routes, choices):
    model = TurnPlanner(a, cfg)
    plan = digest(out / "settings.json")
    for key, kind in routes.items():
        if kind != "spell":
            continue
        i, s = map(int, key.split("-"))
        f = out / (key + ".json.gz")
        g = games[i]
        if not f.exists():
            print("start", key, flush=True)
            ref = load(a / f"dev/{i:03}.json.gz")
            host = Host(g["file"], g["pair"], "115", MODE, actor=a / "actor-segments")
            start = cpu()
            try:
                driver = CachedSearch(
                    Watch(host, segments=True),
                    a
                    / "cache"
                    / cfg["actor_sha256"]
                    / digest(a / "dev/settings.json")
                    / key,
                )
                player = Combined(model.new(s), texts, ids)
                d = play(driver, g["seed"], s, player, ref)
                check(
                    player.payment == choices[key]
                    and d["changes"][0]["index"] == player.payment["index"],
                    "incorrect departure",
                )
            finally:
                host.close()
            replay = (
                partial(g, d, len(d["changes"])) if "error" not in d["end"] else None
            )
            d.update(
                plan=plan,
                payment=player.payment,
                replay=replay,
                matchup=g,
                cpu=cpu() - start,
            )
            save(f, d)
        validate(load(f), choices[key], g, s, plan)
        print("checked", key, flush=True)


def validate(record, move, g, seat, plan):
    check(
        record["payment"] == move
        and record["plan"] == plan
        and record["matchup"] == g
        and record["seat"] == seat,
        "wrong game",
    )
    first = record["changes"][0]
    check(
        first["index"] == move["index"]
        and first["observation"] == move["observation"]
        and first["choice"] == 1
        and first["base"] == 0,
        "wrong intervention",
    )
    if "error" not in record["end"]:
        check(
            "winner" in record["replay"]
            and all(
                record["replay"].get(k) == record["end"].get(k)
                for k in ("winner", "life", "turn")
            ),
            "replay mismatch",
        )


def report(a, out, games, routes, choices):
    original = a / "land-dev/comparison/settings.json"
    detail = load(original)
    land = load(a / "land-dev/settings.json")
    plan = digest(out / "settings.json")
    check(
        detail["plan"] == digest(a / "land-dev/settings.json")
        and summary(detail["rows"]) == detail["summary"],
        "wrong land-only reference",
    )
    rows = []
    for info in detail["rows"]:
        i, s = info["deal"], info["seat"]
        g = games[i]
        key = f"{i:03}-{s}"
        kind = routes[key]
        if kind == "control":
            check(
                info["record"] is None and info["control"] == info["land"],
                "missing land",
            )
            record = load(a / f"resources-segments/{key}.json.gz")
            h = None
        else:
            f = (a / "land-dev" if kind == "land" else out) / (key + ".json.gz")
            record = load(f)
            h = digest(f)
            if kind == "land":
                check(h == info["record"], "changed land trace")
                validate(record, land["selected"][key], g, s, detail["plan"])
            else:
                validate(record, choices[key], g, s, plan)
        rows.append(
            dict(
                deal=i,
                seat=s,
                control=info["control"],
                land=win(record),
                replay=bool(h and record["replay"] is not None),
                error="error" in record["end"],
                record=h,
                route=kind,
                land_only=info["land"],
            )
        )

    def result(table):
        part = summary(table)
        part["wins"]["combined"] = part["wins"].pop("land")
        return part

    comparison = dict(
        original=result(rows),
        land_only=result([dict(r, control=r["land_only"]) for r in rows]),
    )
    manifest(
        out / "comparison",
        dict(
            plan=plan,
            reference=digest(original),
            games=[
                dict(
                    deal=r["deal"],
                    seat=r["seat"],
                    control=r["control"],
                    land=r["land_only"],
                    combined=r["land"],
                    error=r["error"],
                    route=r["route"],
                    record=r["record"],
                )
                for r in rows
            ],
            summary=comparison,
        ),
    )
    print(comparison)


if __name__ == "__main__":
    torch.set_num_threads(1)
    a = Path(sys.argv[1])
    out, games, cfg, texts, ids, routes, choices = register(a)
    print(
        "registered",
        digest(out / "settings.json"),
        [k for k, v in routes.items() if v == "spell"],
        flush=True,
    )
    if "--register-only" not in sys.argv:
        if "--report" not in sys.argv:
            new_games(a, out, games, cfg, texts, ids, routes, choices)
        if (a / "land-dev/comparison/settings.json").is_file():
            report(a, out, games, routes, choices)
        else:
            print("Waiting for land-only comparison. Recheck with --report.")
