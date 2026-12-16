"""Recompute campaign scores from paired outcomes, with optional native replays."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import numpy as np

from jepa_campaign import settings, score, CONFIRMATIONS
from jepa_features import digest
from jepa_match import verify
from jepa_report import interval
from jepa_worlds import read


def count(rows):
    totals = Counter()
    for r in rows:
        if r["error"]:
            totals["errors"] += 1
        elif r["winner"] is None:
            totals["draws"] += 1
        elif r["winner"] == r["seat"]:
            totals["wins"] += 1
        else:
            totals["losses"] += 1
    return dict(games=len(rows), **totals, mean=totals["wins"] / len(rows))


def audit(data, g, seat):
    if data["seed"] != g["seed"] or data["seat"] != seat or data.get("matchup", g) != g:
        raise ValueError("wrong deal")
    if any("intent" in p or "intent_from" in p for p in data["probes"]):
        from jepa_intent import verify as verify_intent

        verify_intent(data, seat)
    moves = []
    windows = set()
    last = -1
    follow_through = -1
    plans = {}
    relays = {}
    beam = None
    for p in data["probes"]:
        if "extra_window" in p:
            from jepa_windows import verify as verify_window, LIMIT

            verify_window(p)
            key = (p["turn"], p["extra_window"])
            if key in windows or len(windows) >= LIMIT:
                raise ValueError("repeated or excessive extra window")
            windows.add(key)
        if p["turn"] <= follow_through:
            raise ValueError("intervened during a committed rollout")
        if not last < p["index"] < data["prompts"] or p["chosen"] not in p["choices"]:
            raise ValueError("bad decision order")
        last = p["index"]
        if "action_prior" in p:
            prior = p["action_prior"]
            values = np.asarray(prior["scores"])
            if (
                prior["choices"] != p.get("screen", p)["choices"]
                or values.shape != (len(prior["choices"]),)
                or not np.isfinite(values).all()
                or (values < 0).any()
                or (values > 1).any()
            ):
                raise ValueError("invalid action prior")
            if "impact" in prior:
                probs = np.asarray(prior["impact"])
                if (
                    probs.shape != (len(values) - 1, 3)
                    or not np.isfinite(probs).all()
                    or (probs < 0).any()
                    or not np.allclose(probs.sum(1), 1)
                    or values[0] != 0.5
                    or not np.allclose(
                        values[1:],
                        np.clip(0.5 + probs[:, 0] - probs[:, 1], 0, 1),
                        atol=1e-7,
                    )
                ):
                    raise ValueError("invalid decision impact")
        if "endings" in p:
            from jepa_endings import verify

            verify(p, seat)
        if "alert" in p:
            from jepa_rollforward import imminent

            alert = p["alert"]
            first = next(t for t in p["trials"] if "values" in t)
            if (
                p["horizon"] != alert["horizon"] + 2
                or first["salt"] != alert["salt"]
                or len(alert["risk"]) != len(p["choices"])
                or not imminent(alert["risk"])
            ):
                raise ValueError("invalid threat extension")
        if "beam_from" in p:
            i = p["step"]
            if (
                not beam
                or p["beam_from"] != beam["index"]
                or p["turn"] != beam["turn"]
                or not 0 <= i < len(beam["beam"]["steps"])
                or not beam["changed_steps"]
                or i != beam["changed_steps"].pop(0)
                or beam["beam"]["steps"][i]
                != [p["observation"], p["ask"], p["choices"][0], p["chosen"]]
                or p["trials"] != beam["beam"]["samples"]
            ):
                raise ValueError("unmatched beam decision")
        else:
            beam = None
        if "beam" in p:
            b = p["beam"]
            steps = b["steps"]
            samples = b["samples"]
            if (
                len(steps) > 8
                or b["path"] != [p["chosen"]] + [s[3] for s in steps]
                or len({s["salt"] for s in samples}) != 2
                or len(samples) != 2
                or p["beam_search"]["salt"] in {s["salt"] for s in samples}
                or not any(
                    q == b["path"]
                    for level in p["beam_search"]["rounds"]
                    for q, _ in level
                )
                or any(
                    t["trace"] != [s[:3] for s in steps] or len(t["values"]) != 2
                    for t in samples
                )
                or (p["chosen"] != p["choices"][0] and p["trials"] != samples)
            ):
                raise ValueError("invalid sampled beam")
            gains = np.array([t["values"][1] - t["values"][0] for t in samples])
            if (
                not np.isfinite(gains).all()
                or gains.min() < -0.01
                or gains.mean() < b["margin"]
            ):
                raise ValueError("unsupported beam")
            beam = dict(
                p, changed_steps=[j for j, s in enumerate(steps) if s[2] != s[3]]
            )
        if "rounds" in p:
            from jepa_tournament import verify

            verify(p)
        if p.get("outlook_win"):
            from jepa_outlook import improves, shortlist

            initial = dict(p, **p["initial"])
            rival = shortlist(initial)
            paired = [t["values"] for t in p["trials"] if "values" in t]
            if (
                p["horizon"] != 5
                or initial["chosen"] != p["choices"][0]
                or rival is None
                or p["choices"] != [initial["chosen"], initial["choices"][rival]]
                or p["chosen"] != p["choices"][1]
                or not 4 <= len(paired) <= 6
                or any(len(t) != 2 for t in paired)
                or not improves([b - a for a, b in paired])
            ):
                raise ValueError("invalid long-horizon intervention")
        if "round" in p:
            comparison = p["round"]
            evidence = [t for t in p["trials"] if "values" in t]
            rounds = comparison["trials"]
            if (
                comparison["horizon"] != p["horizon"] + 2
                or [t["salt"] for t in rounds]
                != [t["salt"] for t in evidence[: len(rounds)]]
                or comparison["choices"][0] != p["choices"][0]
                or p["chosen"] not in comparison["choices"]
                or (
                    p["chosen"] != comparison["original"]
                    and (
                        len(rounds) != 2
                        or any(len(t.get("values", [])) != 2 for t in rounds)
                    )
                )
            ):
                raise ValueError("invalid paired trajectory")
        if "relay_path" in p:
            if not p.get("relay_search") or not 1 <= len(p["relay_path"]) <= 6:
                raise ValueError("invalid relay path")
            relays[last] = p
        if "origin" in p:
            parent = relays.pop(p["origin"], None)
            if (
                parent is None
                or p.get("relay") != []
                or p["turn"] != parent["turn"]
                or list(parent["relay_path"][-1])
                != [p["observation"], p["choices"][0], p["ask"]]
                or {t["salt"] for t in p["trials"]}
                != {t["salt"] for t in parent["trials"] if "values" in t}
            ):
                raise ValueError("unmatched relay choice")
        if "follow_through" in p:
            if (
                "screen" not in p
                or p["horizon"] not in (2, 3)
                or p["chosen"] == p["choices"][0]
                or p["follow_through"] != p["turn"] + p["horizon"]
            ):
                raise ValueError("invalid continuation deadline")
            follow_through = p["follow_through"]
        if p["chosen"] == p["choices"][0]:
            continue
        valid = [t for t in p["trials"] if "values" in t]
        if len({t["salt"] for t in valid}) < 2 or any(
            len(t["values"]) != len(p["choices"]) for t in valid
        ):
            raise ValueError("insufficient paired evidence")
        if "plan" in p:
            if p["ask"] != "Priority" or any(
                t.get("steps") != p["plan"] for t in valid
            ):
                raise ValueError("reserve plans disagree")
            plans[p["index"]] = (p, 0)
        if "planned_by" in p:
            parent, step = plans.get(p["planned_by"], (None, 0))
            if (
                parent is None
                or p["ask"] != "Priority"
                or p["turn"] != parent["turn"]
                or p["trials"] != parent["trials"]
                or step >= len(parent["plan"])
                or p["step"] != step
                or parent["plan"][step]
                != [p["observation"], p["choices"][0], p["chosen"]]
            ):
                raise ValueError("unmatched reserve action")
            plans[p["planned_by"]] = (parent, step + 1)
        moves.append(
            dict(
                index=p["index"],
                turn=p["turn"],
                ask=p["ask"],
                base=p["choices"][0],
                choice=p["chosen"],
                observation=p["observation"],
            )
        )
    if data["changes"] != moves:
        raise ValueError("unexplained move")
    end = data["end"]
    if ("winner" in end) == ("error" in end) or end.get("winner") not in (None, 0, 1):
        raise ValueError("bad terminal")
    return dict(
        seed=g["seed"],
        seat=seat,
        format=g["format"],
        winner=end.get("winner"),
        error=end.get("error"),
        changes=len(moves),
    )


def policy_pair(settings_pair):
    """Compare the new policy to a settings-matched historical player.

    Compare all shared inputs, including the native actor. Allow missing
    options only for disabled features introduced after the baseline.
    """
    a, b = [d["cfg"] for d in settings_pair]
    if (
        bool(a.get("intent")) == bool(a.get("windows"))
        or b.get("intent")
        or b.get("windows")
    ):
        raise ValueError("expected one additional policy and an ordinary control")
    for cfg in (a, b):
        if (
            cfg["profile"] != "resources"
            or cfg["value"] != "both"
            or not cfg["segments"]
        ):
            raise ValueError("unexpected turn policy settings")
        window = cfg.pop("windows", False)
        if cfg.pop("intent", False) or window:
            if cfg.pop("texts_sha256") != digest("texts.json"):
                raise ValueError("changed card text")
        if window:
            cfg.pop("race_sha256")
            cfg.pop("dual_sha256")
        for key, default in (
            ("develop", False),
            ("endings", False),
            ("contrast", None),
            ("impact", None),
            ("transformer", None),
            ("card_mode", "paired"),
        ):
            if cfg.pop(key, default) != default:
                raise ValueError("unexpected other treatment")
        cfg.pop("code_sha256")
    if settings_pair[0] != settings_pair[1]:
        raise ValueError("unmatched policy control")


def temporal_pair(settings_pair):
    """Require the same search, sampler and position ensemble in both arms."""
    for settings in settings_pair:
        cfg = settings["cfg"]
        if (
            cfg["value"] not in ("both", "temporal", "temporal-far")
            or cfg["profile"] != "resources"
            or not cfg.get("segments")
            or not cfg.get("condition")
            or not cfg.get("position_sha256")
            or not cfg.get("actor_sha256")
            or (cfg["value"] != "both" and "jepa_temporal.py" not in cfg["code_sha256"])
        ):
            raise ValueError("unmatched temporal comparison")
        for key, default in (
            ("develop", False),
            ("endings", False),
            ("intent", False),
            ("windows", False),
            ("contrast", None),
            ("impact", None),
            ("transformer", None),
            ("card_mode", "paired"),
        ):
            if cfg.pop(key, default) != default:
                raise ValueError("unexpected extra treatment")
    a, b = (s["cfg"] for s in settings_pair)
    if "both" not in (a["value"], b["value"]) and a["code_sha256"] != b["code_sha256"]:
        raise ValueError("different temporal implementations")


def contrast(folder, control, rows, *, profile=False):
    """Pair the two policies by game seat and resample whole deals."""
    settings_pair = [
        json.loads((f / "settings.json").read_text()) for f in (folder, control)
    ]
    variants = []
    windows = settings_pair[0]["cfg"].get("windows", False)
    hand = settings_pair[0]["cfg"].get("hand_history", False)
    if hand:
        from jepa_hand_game import compare

        if profile:
            raise ValueError("use a matched sampler control")
        variants = compare(settings_pair)
    policy = windows or settings_pair[0]["cfg"].get("intent", False)
    if any(s["cfg"]["value"] in ("temporal", "temporal-far") for s in settings_pair):
        if profile or policy:
            raise ValueError("expected a matched evaluator comparison")
        temporal_pair(settings_pair)
    if policy:
        policy_pair(settings_pair)
        variants = [
            "extra windows" if windows else "contingent",
            "historical resources",
        ]
    for settings in [] if policy or hand else settings_pair:
        config = settings["cfg"]
        if profile:
            variant = config.pop("profile")
            variants.append(variant)
            # The timing policy reads the hand's printed card text. Keep
            # the actor, source and all evaluator inputs fixed.
            if (
                variant == "timing"
                and config["value"] == "both"
                and not config.get("posterior")
            ):
                config.pop("texts_sha256")
            continue
        variant = config.pop("value")
        impact = config.pop("impact", None)
        if impact:
            config.pop("impact_sha256")
        if config.get("transformer"):
            name = config.pop("transformer")
            tag = config.pop("card_mode")
            if impact:
                tag += "/" + impact
            variants.append(f"{variant}+{name}/{tag}")
            config.pop("transformer_sha256")
            if variant == "both":
                config.pop("texts_sha256")
        else:
            config.pop("transformer", None)
            config.pop("card_mode", None)
            variants.append(variant)
        # The selected auxiliary checkpoint is part of the evaluator.
        # Preserve all shared inputs including the actor and position net.
        if variant in ("reversal", "views-opposed"):
            config.pop("dual_sha256")
        if variant == "reversal":
            config.pop("reversal_sha256")
        if variant in ("reversal", "views-guide"):
            config.pop("race_sha256")
            config.pop("texts_sha256")
        if variant in ("race", "mix"):
            config.pop("race_sha256")
        if variant in ("table", "cards"):
            config.pop("table_sha256")
        if variant in (
            "imminent",
            "round-control",
            "round-jepa",
            "rounds",
            "round-mix",
        ):
            config.pop("rollforward_sha256")
            if not config.get("posterior"):
                config.pop("texts_sha256")
        config.pop("code_sha256")
    if settings_pair[0] != settings_pair[1]:
        raise ValueError("comparison changes more than the selected component")
    if len(rows) % 2 or not rows or not (control / "result.json").exists():
        raise ValueError("incomplete comparison")
    delta = []
    divergent = 0
    summary = Counter()
    for i, r in enumerate(rows):
        filename = f"{i//2:03}-{i%2}.json.gz"
        a = read(folder / filename)
        b = read(control / filename)
        if a["matchup"] != b["matchup"] or a["seat"] != b["seat"] or r["seat"] != i % 2:
            raise ValueError("unpaired trial")
        divergent += a["changes"] != b["changes"]
        if policy:
            field = "extra_window" if windows else "intent"
            roots = [p for p in a["probes"] if field in p]
            accepted = [p for p in roots if p["chosen"] != p["choices"][0]]
            summary["proposed"] += len(roots)
            summary["accepted"] += len(accepted)
            summary["games_with_policy"] += bool(accepted)
            if windows:
                summary.update(p[field] for p in accepted)
            else:
                summary["follow_up_changes"] += sum(p[field]["edits"] for p in accepted)
            first = accepted[0]["index"] if accepted else float("inf")
            before = lambda record: [m for m in record["changes"] if m["index"] < first]
            if windows and before(a) != before(b):
                raise ValueError("primary choices changed before the first new move")
            # Contingent proposals can displace a later ordinary search.
            summary["other_divergent_prefixes"] += before(a) != before(b)
        delta.append(
            int(a["end"].get("winner") == i % 2) - int(b["end"].get("winner") == i % 2)
        )
    return dict(
        **(
            {"policies": variants, "policy_counts": dict(summary)}
            if policy
            else {"profiles" if profile else "evaluators": variants}
        ),
        control=digest(control / "settings.json"),
        games=len(rows),
        different_moves=divergent,
        gained=delta.count(1),
        lost=delta.count(-1),
        **interval(np.array(delta).reshape(-1, 2).mean(1)),
    )


def run(refs, folder, workers, verify_all, versus=None, profile_control=None):
    panel = json.loads((refs / "settings.json").read_text())
    variant = json.loads((folder / "settings.json").read_text())
    split = panel["split"]
    if panel != settings(split) or variant["schedule"] != digest(
        refs / "settings.json"
    ):
        raise ValueError("changed schedule")
    if len(list(folder.glob("*.json.gz"))) != len(panel["games"]) * 2:
        raise ValueError("incomplete campaign")
    history = None
    if variant["cfg"].get("hand_history"):
        from jepa_hand_game import prior

        history = prior(refs.parent, variant["cfg"])

    def duel(job):
        i, seat = divmod(job, 2)
        g = panel["games"][i]
        data = read(folder / f"{i:03}-{seat}.json.gz")
        if split in CONFIRMATIONS and "matchup" not in data:
            raise ValueError("unidentified confirmation")
        row = audit(data, g, seat)
        if variant["cfg"]["value"] in ("temporal", "temporal-far"):
            from jepa_temporal import verify as verify_temporal

            verify_temporal(data, variant["cfg"]["value"])
        if split not in CONFIRMATIONS:
            ref = read(refs / f"{i:03}.json.gz")
            if ref["game"] != g:
                raise ValueError("different reference game")
            end = ref["end"]
            row["swing"] = 0
            if (
                end.get("winner") in (0, 1)
                and row["winner"] in (0, 1)
                and row["winner"] != end["winner"]
            ):
                if not row["changes"]:
                    raise ValueError("winner changed without intervention")
                row["swing"] = 1 if row["winner"] == seat else -1
        if verify_all or split in CONFIRMATIONS:
            if history is not None:
                verify(g, data, history)
            else:
                verify(g, data)
        return row

    with ThreadPoolExecutor(workers) as pool:
        rows = list(pool.map(duel, range(len(panel["games"]) * 2)))
    report = score(rows)
    if count(rows)["mean"] != report["mean"]:
        raise ValueError("score mismatch")
    stored = json.loads((folder / "result.json").read_text())
    if any(stored[k] != v for k, v in report.items()):
        raise ValueError("changed score")
    report.update(
        split=split,
        config=digest(folder / "settings.json"),
        changes=sum(x["changes"] for x in rows),
        by_format={
            f: count([x for x in rows if x["format"] == f])
            for f in sorted({x["format"] for x in rows})
        },
        by_seat={str(s): count([x for x in rows if x["seat"] == s]) for s in range(2)},
        native_replays=(
            (len(rows) - report["outcomes"]["errors"])
            if verify_all or split in CONFIRMATIONS
            else 0
        ),
    )
    if split in CONFIRMATIONS:
        report["target_met"] = report["outcomes"]["wins"] * 10 >= 7 * len(rows)
    else:
        report.update(
            help=sum(r["swing"] == 1 for r in rows),
            harm=sum(r["swing"] == -1 for r in rows),
        )
        if any(report[k] != stored[k] for k in ("help", "harm", "changes")):
            raise ValueError("inconsistent intervention summary")
    if versus or profile_control:
        if split in CONFIRMATIONS:
            raise ValueError("no ablations on the confirmation panel")
        report["contrasts"] = [contrast(folder, f, rows) for f in (versus or [])]
        if profile_control:
            report["contrasts"].append(
                contrast(folder, profile_control, rows, profile=True)
            )
    (folder / "audit.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("refs", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--verify-all", action="store_true")
    p.add_argument("--versus", type=Path, nargs="+")
    p.add_argument("--profile-control", type=Path)
    run(**vars(p.parse_args()))
