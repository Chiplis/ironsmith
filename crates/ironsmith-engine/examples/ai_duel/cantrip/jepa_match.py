"""Play a frozen multi-decision challenger against v115 on a specified schedule."""

import argparse
import csv
import hashlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import time

import torch
from jepa_campaign import settings, score, CONFIRMATIONS
from jepa_features import digest
from jepa_intervene import MODE
from jepa_turn import TurnPlanner, ROUND_MODELS, VIEW_MODELS
from jepa_worlds import Host, check_root, fingerprint, manifest, read, save


class CachedSearch:
    """Memoize sampled states for identical development trajectories only."""

    def __init__(self, host, folder):
        self.host = host
        self.folder = folder
        self.path = hashlib.sha256()
        self.hits = 0
        folder.mkdir(parents=True, exist_ok=True)

    def ask(self, cmd, *args):
        event = json.dumps([cmd, *args], sort_keys=True, separators=(",", ":")).encode()
        if cmd in (
            "conditioned",
            "lines",
            "opposed",
            "formation",
            "reserve",
            "relay",
            "beam",
            "endings",
        ):
            key = self.path.copy()
            key.update(event)
            dest = self.folder / (key.hexdigest() + ".json.gz")
            if dest.exists():
                self.hits += 1
                return read(dest)
            result = self.host.ask(cmd, *args)
            save(dest, result)
            return result
        row = self.host.ask(cmd, *args)
        self.path.update(event)
        if "x" in row:
            self.path.update(fingerprint(row).encode())
        return row


class Watch:
    """Stream through ordinary decisions, checkpoint only on a search request."""

    def __init__(self, host, *, segments=False):
        self.host = host
        self.segments = segments
        self.live = None

    def ask(self, cmd, *args):
        if self.segments and cmd == "start":
            cmd = "start_segments"
        if cmd in ("play", "finish"):
            row = self.host.ask("play" if self.live is not None else "watch", *args)
            self.live = row if row.get("watching") else None
            return row
        self.pause()
        return self.host.ask(cmd, *args)

    def pause(self):
        if self.live is not None:
            paused = self.host.ask("checkpoint")
            check_root(self.live, paused)
            if paused.get("node") != 0:
                raise ValueError("lost live root")
            self.live = None
            return paused.get("after_resolution", False)
        return False


def play(host, seed, seat, player, reference=None):
    start = time.monotonic()
    row = host.ask("start", seed, 2)
    prev = None
    stream = False
    changes = []
    i = 0
    while "x" in row:
        if i >= 1800:
            row = dict(error="prompt cap")
            break
        if "truth" in row or row["actor"] not in (0, 1):
            raise ValueError("hidden input or unknown player")
        if reference and not changes:
            check_root(reference["rows"][i], row)
        move = row["base"]
        if row["actor"] == seat and not stream:
            move = player.decide(host, row, prev, i)
            if not 0 <= move < bytes.fromhex(row["x"])[4]:
                raise ValueError("illegal move")
            if move != row["base"]:
                changes.append(
                    dict(
                        index=i,
                        turn=row["turn"],
                        ask=row["ask"],
                        base=row["base"],
                        choice=move,
                        observation=fingerprint(row),
                    )
                )
        prev = row if row["actor"] == seat else None
        switch = not stream and player.done()
        row = host.ask("finish" if switch else "play", move)
        stream |= switch
        i += 1
    if "winner" not in row and "error" not in row:
        raise ValueError("missing result")
    if reference and not changes and "winner" in reference["end"]:
        if any(
            reference["end"].get(k) != row.get(k) for k in ("winner", "turn", "life")
        ):
            raise ValueError("unchanged outcome diverged")
    return dict(
        seat=seat,
        seed=seed,
        end=row,
        changes=changes,
        probes=player.probes,
        cost=player.cost,
        prompts=i,
        seconds=round(time.monotonic() - start, 3),
    )


def partial(game, data, n, history=None):
    """Replay the challenger choices with the original executable, without simulation."""
    if not 0 <= n <= len(data["changes"]):
        raise ValueError("bad intervention count")
    policy = None
    replay = None
    if history is not None and n == len(data["changes"]):
        from jepa_hand_game import Replay

        replay = Replay(data, history)
    if n == len(data["changes"]) and any("intent" in p for p in data.get("probes", ())):
        from jepa_intent import Replay

        policy = Replay(data)
    windows = {p["index"]: p for p in data.get("probes", ()) if "extra_window" in p}
    h = Host(game["file"], game["pair"], "115", MODE)
    try:
        moves = {m["index"]: m for m in data["changes"][:n]}
        row = h.ask("start", game["seed"], 2)
        index = 0
        while "x" in row:
            if index >= 1800:
                row = dict(error="prompt cap")
                break
            pick = row["base"]
            if replay is not None:
                replay.check(index, row)
            if index in windows and n == len(data["changes"]):
                from jepa_windows import verify as verify_window

                if row["actor"] != data["seat"]:
                    raise ValueError("wrong window perspective")
                verify_window(windows.pop(index), row)
            if index in moves:
                m = moves.pop(index)
                if (
                    row["actor"] != data["seat"]
                    or m["base"] != pick
                    or fingerprint(row) != m["observation"]
                ):
                    raise ValueError("replay mismatch")
                pick = m["choice"]
            if policy is not None:
                policy.check(index, row, pick)
            row = h.ask("play" if index else "finish", pick)
            index += 1
        if policy is not None:
            policy.finish()
            if policy.starts:
                raise ValueError("unreached policy decision")
        if replay is not None:
            replay.finish()
        if windows and n == len(data["changes"]):
            raise ValueError("unreached window")
        if moves:
            raise ValueError("unreached move")
        if n == len(data["changes"]) and (
            index != data["prompts"]
            or any(row.get(k) != data["end"].get(k) for k in ("winner", "turn", "life"))
        ):
            raise ValueError("different realized result")
        return row
    finally:
        h.close()


def verify(game, data, history=None):
    if "error" not in data["end"]:
        partial(game, data, len(data["changes"]), history)


def run(root, out, split, workers, limit, verify_results, **cfg):
    torch.set_num_threads(1)
    if workers < 1 or limit < 0 or cfg["budget"] < 0 or not 0 < cfg["margin"] <= 1:
        raise ValueError("invalid experiment settings")
    minimum = cfg.get("minimum", -0.01)
    if not -0.01 <= minimum <= 1 or (
        minimum != -0.01
        and (
            cfg["profile"] not in ("guide", "resources", "route", "tempo")
            or cfg.get("formation")
        )
    ):
        raise ValueError("minimum gains require a paired search profile")
    refs = root / "dev" if split == "development" else root / split
    plan = settings(split)
    if plan != json.loads((refs / "settings.json").read_text()):
        raise ValueError("changed benchmark")
    if split in CONFIRMATIONS:
        raise ValueError("run jepa_confirm.py with an audited validation player")
    if cfg.get("memo") and (split != "development" or not cfg["watch"]):
        raise ValueError("cache is restricted to development with streaming")
    actor = Path("actor").resolve() if cfg["legacy"] else root / "actor-public"
    if cfg["legacy"] and cfg["watch"]:
        raise ValueError("watch requires the new actor")
    if cfg.get("condition"):
        if cfg["legacy"]:
            raise ValueError("conditional search requires the new actor")
    if cfg["profile"] in (
        "guide",
        "reply",
        "distribution",
        "interrupt",
        "initiative",
    ) or cfg.get("posterior"):
        if not cfg["condition"]:
            raise ValueError("this profile requires conditional forecasts")
    if cfg["profile"] == "conserve" and not cfg.get("posterior"):
        raise ValueError("conserve compares the uniform and learned hand distributions")
    if cfg["profile"] in (
        "cascade",
        "tactics",
        "conserve",
        "consensus",
        "recovery",
        "follow",
        "durable",
        "resources",
        "outlook",
        "timing",
        "tournament",
        "beam",
        "patience",
        "pressure",
    ):
        if not cfg["condition"] or cfg["width"] or cfg["horizon"]:
            raise ValueError(
                "this profile sets its own depth and requires conditioned sampling"
            )
    if cfg["profile"] in (
        "joint",
        "priority",
        "settle",
        "sequence",
        "reserve",
        "counterplay",
    ):
        if not cfg["width"] or not cfg["condition"]:
            raise ValueError(
                "joint search requires a positive width and conditional sampling"
            )
        if cfg["profile"] == "joint":
            actor = root / "actor-joint"
    if cfg.get("width") and (
        not cfg.get("condition")
        or not 1 <= cfg["width"] <= 8
        or not 0 <= cfg["horizon"] <= 6
    ):
        raise ValueError("invalid compound search")
    if cfg["value"] in ("dual", "opposed"):
        if not cfg["condition"] or cfg["width"]:
            raise ValueError("paired views require conditioned single-move forecasts")
        actor = root / "actor-dual"
        cfg["dual_sha256"] = digest(root / "dual.pt")
    if cfg.get("segments"):
        if not cfg["watch"] or not cfg["condition"]:
            raise ValueError(
                "resolution checkpoints require streaming and conditioned samples"
            )
        actor = root / "actor-segments"
    if cfg.get("formation"):
        if not cfg.get("segments") or cfg["value"] in ("dual", "opposed"):
            raise ValueError(
                "formation requires resolution checkpoints and an acting-seat evaluator"
            )
        actor = root / "actor-formation"
    if cfg["profile"] == "relay":
        if (
            not cfg.get("segments")
            or cfg.get("formation")
            or not 1 <= cfg["width"] <= 4
            or cfg["horizon"]
        ):
            raise ValueError("relay requires segmented joint search at adaptive depth")
        actor = root / "actor-relay"
    if cfg.get("archive_guide"):
        if (
            cfg["profile"] not in ("guide", "initiative", "trajectory")
            or not cfg.get("watch")
            or cfg.get("segments")
            or cfg.get("posterior")
            or cfg["value"] != "mix"
        ):
            raise ValueError(
                "the archived guide actor requires the original sampling configuration"
            )
        actor = root / "actor-guide"
    if cfg["profile"] == "trajectory" and (
        not cfg.get("condition")
        or cfg["horizon"]
        or not cfg.get("width")
        or cfg.get("posterior")
        or cfg.get("formation")
    ):
        raise ValueError(
            "temporal review requires uniform joint forecasts at adaptive depth"
        )
    if cfg["profile"] in ("beam", "tournament") and (
        not cfg.get("segments") or cfg.get("formation") or cfg.get("posterior")
    ):
        raise ValueError("this search requires uniform, segmented forecasts")
    if cfg.get("intent"):
        if (
            not cfg.get("segments")
            or cfg["profile"] != "resources"
            or cfg["value"] not in ("both", "mix")
            or cfg.get("width")
            or cfg["asks"]
            or any(
                cfg.get(k)
                for k in (
                    "formation",
                    "posterior",
                    "gate",
                    "develop",
                    "endings",
                    "transformer",
                )
            )
        ):
            raise ValueError(
                "turn policies require the standard segmented resources planner"
            )
        cfg["texts_sha256"] = digest("texts.json")
        actor = root / "actor-beam"
    if cfg["profile"] == "beam":
        actor = root / "actor-beam"
    if cfg["profile"] == "timing":
        if not cfg.get("segments") or cfg.get("formation") or cfg.get("posterior"):
            raise ValueError("timing requires segmented search and uniform samples")
        actor = root / "actor-timing"
    if cfg["profile"] == "reserve":
        if not cfg.get("segments") or cfg.get("formation") or cfg.get("posterior"):
            raise ValueError("reserve requires segmented search and uniform samples")
        actor = root / "actor-reserve"
    if cfg["profile"] == "strategy" and (
        not cfg.get("formation") or not cfg["width"] or cfg["horizon"]
    ):
        raise ValueError(
            "strategy requires joint combat, a positive width and adaptive depth"
        )
    if cfg["value"] in VIEW_MODELS:
        if (
            cfg["profile"] not in ("resources", "guide", "initiative")
            or not cfg.get("segments")
            or cfg["asks"]
            or any(
                cfg.get(k)
                for k in (
                    "formation",
                    "posterior",
                    "gate",
                    "transformer",
                    "develop",
                    "intent",
                    "endings",
                )
            )
        ):
            raise ValueError(
                "paired reversal search requires unmodified conditioned forecasts"
            )
        actor = root / "actor-rounds"
        if cfg["value"] in ("views-opposed", "reversal"):
            cfg["dual_sha256"] = digest(root / "dual.pt")
        if cfg["value"] == "reversal":
            cfg["reversal_sha256"] = digest(root / "reversal-38" / "reversal.json")
    if cfg["value"] in ROUND_MODELS:
        if cfg["value"] == "imminent" and cfg["profile"] != "resources":
            raise ValueError("imminent threats require resources search")
        if (
            not cfg.get("segments")
            or cfg.get("formation")
            or cfg["profile"]
            not in (
                "resources",
                "guide",
                "initiative",
                "follow",
                "tactics",
                "tempo",
                "turn",
                "recovery",
                "durable",
            )
        ):
            raise ValueError(
                "the recurrent evaluator requires segmented search with matched views"
            )
        actor = root / "actor-rounds"
        cfg["rollforward_sha256"] = digest(root / "rollforward.pt")
        cfg["texts_sha256"] = digest("texts.json")
    if cfg.get("develop"):
        if (
            not cfg.get("segments")
            or cfg.get("formation")
            or cfg.get("posterior")
            or cfg["profile"] not in ("resources", "initiative", "guide")
            or cfg["value"] not in ("mix", "both")
            or cfg.get("asks")
            or cfg.get("gate")
        ):
            raise ValueError(
                "early development requires uniform sampling and an acting-seat evaluator"
            )
        cfg["texts_sha256"] = digest("texts.json")
    if cfg.get("endings"):
        if (
            not cfg.get("segments")
            or cfg.get("formation")
            or cfg.get("posterior")
            or cfg.get("develop")
            or cfg.get("gate")
            or cfg["profile"] not in ("guide", "initiative", "resources")
            or cfg["value"] not in ("both", "mix")
        ):
            raise ValueError("terminal comparisons require uniform segmented forecasts")
        actor = root / "actor-endings"
    if cfg.get("impact"):
        from jepa_impact import checkpoint

        if not cfg.get("transformer") or cfg.get("card_mode") != "paired":
            raise ValueError("impact requires paired transformer search")
        cfg["impact_sha256"] = digest(checkpoint(root, cfg["impact"]))
    if cfg.get("transformer"):
        from jepa_card_player import model_path

        if (
            not cfg.get("segments")
            or cfg["value"] not in ("both", "mix")
            or cfg["profile"] not in ("guide", "initiative", "resources")
            or any(
                cfg.get(k)
                for k in ("formation", "gate", "posterior", "develop", "endings")
            )
        ):
            raise ValueError("card evaluator requires standard conditioned search")
        cfg["transformer_sha256"] = digest(model_path(root, cfg["transformer"]))
        cfg["texts_sha256"] = digest("texts.json")
    if cfg.get("contrast"):
        from jepa_contrast import checkpoint

        cfg["contrast_sha256"] = digest(checkpoint(root, cfg["contrast"]))
    if cfg.get("windows"):
        if (
            cfg["profile"] != "resources"
            or cfg["value"] != "both"
            or not cfg.get("segments")
            or cfg["asks"]
            or any(
                cfg.get(k)
                for k in (
                    "posterior",
                    "formation",
                    "gate",
                    "intent",
                    "develop",
                    "endings",
                    "transformer",
                    "contrast",
                )
            )
        ):
            raise ValueError(
                "extra windows require unmodified segmented resources search"
            )
        cfg["dual_sha256"] = digest(root / "dual.pt")
        cfg["texts_sha256"] = digest("texts.json")
        cfg["race_sha256"] = digest(root / "race.pt")
    else:
        cfg.pop("windows", None)
    if cfg["value"] in ("temporal", "temporal-far") and (
        cfg["profile"] != "resources"
        or not cfg.get("segments")
        or any(
            cfg.get(k)
            for k in (
                "width",
                "horizon",
                "posterior",
                "formation",
                "gate",
                "develop",
                "endings",
                "transformer",
                "contrast",
                "windows",
                "intent",
            )
        )
    ):
        raise ValueError(
            "temporal comparison requires unmodified segmented resources search"
        )
    model = TurnPlanner(root, cfg)
    if cfg.get("gate"):
        cfg["gate_sha256"] = digest(root / "gate.json")
    cfg["actor_sha256"] = digest(actor)
    cfg["position_sha256"] = digest(root / "position.pt")
    if cfg["profile"] in ("patience", "reserve", "timing"):
        cfg["texts_sha256"] = digest("texts.json")
    if cfg.get("posterior"):
        cfg["hand_sha256"] = digest(root / "hand.pt")
        cfg["texts_sha256"] = digest("texts.json")
    if cfg["value"] in ("race", "mix", "views-guide", "reversal"):
        cfg["race_sha256"] = digest(root / "race.pt")
        cfg["texts_sha256"] = digest("texts.json")
    if cfg["value"] in ("table", "cards"):
        cfg["table_sha256"] = digest(root / "table.pt")
        cfg["texts_sha256"] = digest("texts.json")
    cfg["code_sha256"] = {
        p.name: digest(p)
        for p in (
            Path(__file__),
            Path(__file__).with_name("jepa_turn.py"),
            Path(__file__).with_name("jepa_position.py"),
            Path(__file__).with_name("jepa_dual.py"),
            Path(__file__).with_name("jepa_combat.py"),
            Path(__file__).with_name("jepa_race.py"),
            Path(__file__).with_name("jepa_table.py"),
            Path(__file__).with_name("jepa_reserve.py"),
            Path(__file__).with_name("jepa_gate.py"),
            Path(__file__).with_name("jepa_horizon.py"),
            Path(__file__).with_name("jepa_outlook.py"),
            Path(__file__).with_name("jepa_tournament.py"),
            Path(__file__).with_name("jepa_beam.py"),
            Path(__file__).with_name("jepa_boundaries.py"),
            Path(__file__).with_name("jepa_rollforward.py"),
            Path(__file__).with_name("jepa_develop.py"),
            Path(__file__).with_name("jepa_endings.py"),
            Path(__file__).with_name("jepa_card_player.py"),
            Path(__file__).with_name("jepa_transformer.py"),
            Path(__file__).with_name("jepa_impact.py"),
            Path(__file__).with_name("jepa_deltas.py"),
            Path(__file__).with_name("network.py"),
            Path(__file__).with_name("build.py"),
            Path(__file__).with_name("jepa_curve.py"),
            Path(__file__).with_name("jepa_posterior.py"),
            Path(__file__).with_name("jepa_worlds.py"),
            Path(__file__).with_name("jepa_campaign.py"),
            Path(__file__).with_name("jepa_features.py"),
            Path(__file__).with_name("jepa_advantage.py"),
            Path(__file__).with_name("search.py"),
        )
    }
    if cfg["value"] in ("temporal", "temporal-far"):
        cfg["code_sha256"]["jepa_temporal.py"] = digest(
            Path(__file__).with_name("jepa_temporal.py")
        )
    if cfg.get("windows"):
        cfg["code_sha256"]["jepa_windows.py"] = digest(
            Path(__file__).with_name("jepa_windows.py")
        )
    if cfg.get("intent"):
        cfg["code_sha256"]["jepa_intent.py"] = digest(
            Path(__file__).with_name("jepa_intent.py")
        )
    if cfg["value"] == "reversal":
        for name in ("jepa_views.py", "jepa_reversal.py"):
            cfg["code_sha256"][name] = digest(Path(__file__).with_name(name))
    if cfg.get("contrast") or cfg["value"] == "reversal":
        for name in (
            "jepa_contrast.py",
            "jepa_leaf_pairs.py",
            "jepa_card_train.py",
            "jepa_card_data.py",
        ):
            cfg["code_sha256"][name] = digest(Path(__file__).with_name(name))
    if cfg.get("hand_history"):
        from jepa_hand_game import CODE, files

        cfg.update(files(root))
        for name in CODE:
            cfg["code_sha256"][name] = digest(Path(__file__).with_name(name))
    else:
        cfg.pop("hand_history", None)
    manifest(out, dict(schedule=digest(refs / "settings.json"), cfg=cfg))
    games = plan["games"][: limit or None]

    def match(i):
        g = games[i]
        path = refs / f"{i:03}.json.gz"
        ref = read(path) if path.exists() else None
        if ref and ref["game"] != g:
            raise ValueError("different matchup")
        results = []
        for seat in (0, 1):
            dest = out / f"{i:03}-{seat}.json.gz"
            if not dest.exists():
                h = Host(g["file"], g["pair"], "115", MODE, actor=actor)
                try:
                    driver = (
                        Watch(h, segments=cfg.get("segments")) if cfg["watch"] else h
                    )
                    if cfg.get("memo"):
                        folder = (
                            root
                            / "cache"
                            / cfg["actor_sha256"]
                            / digest(refs / "settings.json")
                            / f"{i:03}-{seat}"
                        )
                        driver = CachedSearch(driver, folder)
                    record = play(
                        driver,
                        g["seed"],
                        seat,
                        model.new(seat),
                        ref,
                    )
                    record["matchup"] = g
                    if cfg.get("memo"):
                        record["cost"]["memo"] = driver.hits
                finally:
                    h.close()
                save(dest, record)
            data = read(dest)
            if (
                data.get("matchup") != g
                or data["seed"] != g["seed"]
                or data["seat"] != seat
            ):
                raise ValueError("corrupted trial")
            if verify_results:
                verify(g, data, model.history)
            end = data["end"]
            base = ref["end"] if ref else {}
            gain = None
            if "winner" in base and "winner" in end:
                from jepa_advantage import points

                gain = points(end["winner"], seat) - points(base["winner"], seat)
            results.append(
                dict(
                    game=i,
                    seed=g["seed"],
                    format=g["format"],
                    seat=seat,
                    winner=end.get("winner"),
                    error=end.get("error"),
                    baseline=base.get("winner"),
                    gain=gain,
                    probes=len(data["probes"]),
                    paired=data["cost"].get("paired", 0),
                    changes=len(data["changes"]),
                    seconds=data["seconds"],
                )
            )
            print(
                i,
                seat,
                len(data["probes"]),
                len(data["changes"]),
                gain,
                end.get("error", "ok"),
                data["seconds"],
                flush=True,
            )
        return results

    with ThreadPoolExecutor(workers) as pool:
        rows = [r for pair in pool.map(match, range(len(games))) for r in pair]
    report = score(rows)
    if len(rows) != 2 * len(games):
        raise ValueError("incomplete results")
    report.update(
        probes=sum(r["probes"] for r in rows),
        paired=sum(r["paired"] for r in rows),
        changes=sum(r["changes"] for r in rows),
        help=sum(r["gain"] == 1 for r in rows),
        harm=sum(r["gain"] == -1 for r in rows),
        verified=verify_results,
    )
    with (out / "games.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument(
        "--split",
        choices=("development", "validation"),
        default="development",
    )
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--limit", type=int, default=0)
    p.add_argument("--verify-results", action="store_true")
    p.add_argument("--legacy", action="store_true")
    p.add_argument("--watch", action="store_true")
    p.add_argument("--segments", action="store_true")
    p.add_argument("--formation", action="store_true")
    p.add_argument("--condition", action="store_true")
    p.add_argument("--posterior", action="store_true")
    p.add_argument("--hand-history", action="store_true", help="Sample opposing hands from up to four turns of visible observations")
    p.add_argument(
        "--archive-guide",
        action="store_true",
        help="Use the native host from the original guide experiment",
    )
    p.add_argument(
        "--gate",
        action="store_true",
        help="Check a routed intervention with the learned gate",
    )
    p.add_argument("--memo", action="store_true")
    p.add_argument("--develop", action="store_true")
    p.add_argument("--endings", action="store_true")
    p.add_argument(
        "--windows",
        action="store_true",
        help="Compare omitted activations and pre-land spells",
    )
    p.add_argument(
        "--intent",
        action="store_true",
        help="Compare contingent turn policies after a teacher choice",
    )
    p.add_argument(
        "--transformer", help="Run folder containing a trained Cantrip JEPA checkpoint"
    )
    p.add_argument("--card-mode", choices=("leaf", "paired"), default="paired")
    p.add_argument(
        "--contrast",
        help="Use matched leaf differences with --card-mode leaf --value mix",
    )
    p.add_argument(
        "--impact", help="Use a matched decision-impact checkpoint as the action prior"
    )
    p.add_argument("--width", type=int, default=0)
    p.add_argument(
        "--profile",
        choices=(
            "turn",
            "tempo",
            "guide",
            "sequence",
            "reserve",
            "relay",
            "interrupt",
            "initiative",
            "trajectory",
            "counterplay",
            "route",
            "distribution",
            "strategy",
            "settle",
            "reply",
            "cascade",
            "tactics",
            "consensus",
            "recovery",
            "follow",
            "durable",
            "resources",
            "outlook",
            "timing",
            "tournament",
            "beam",
            "patience",
            "pressure",
            "joint",
            "conserve",
            "priority",
        ),
        default="turn",
    )
    p.add_argument(
        "--value",
        choices=(
            "scalar",
            "jepa",
            "both",
            "temporal",
            "temporal-far",
            "race",
            "mix",
            "dual",
            "opposed",
            "table",
            "cards",
            *ROUND_MODELS,
            *VIEW_MODELS,
        ),
        default="both",
    )
    p.add_argument("--horizon", type=int, default=0)
    p.add_argument("--margin", type=float, default=0.045)
    p.add_argument(
        "--minimum",
        type=float,
        default=-0.01,
        help="Minimum improvement in each sampled world for a changed root decision",
    )
    p.add_argument("--budget", type=int, default=14)
    p.add_argument("--first", type=int, default=2)
    p.add_argument("--asks", nargs="*", default=[])
    run(**vars(p.parse_args()))
