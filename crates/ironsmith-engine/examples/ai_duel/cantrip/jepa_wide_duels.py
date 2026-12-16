"""Paired 48-deal development benchmark of the screened, wider path player."""

from pathlib import Path
from collections import Counter
import argparse, json, resource, time
import numpy as np
import torch

from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_worlds import manifest, read, save, Host, MODE, fingerprint
from jepa_match import play, Watch
from jepa_report import interval
from jepa_views import evidence
from jepa_path_player import BUDGET, MARGIN, FLOOR, Search, verify as check_control
from jepa_windows import candidates, LIMIT
from jepa_turn import tempo_options
from jepa_wide import Wide, reuse, verify, POLICY

HERE = Path(__file__).resolve().parent


def load(p):
    return json.loads(p.read_text())


def register(root, out):
    panel = settings("development")
    base = root / "path-duels"
    control = load(base / "settings.json")
    native = root / "screen-native"
    tested = load(native / "settings.json")
    passes = load(native / "result.json")
    gate = root / "screen-audit"
    fit = root / "path-fit-38/weights/settings.json"
    if (
        panel != load(root / "dev/settings.json")
        or len(panel["games"]) != 48
        or control["development"] != digest(root / "dev/settings.json")
        or control["baseline"] != panel["checksums"]
        or control["weights"] != digest(fit)
        or control["models"] != evidence(root)
        or control["mode"] != MODE
        or (control["budget"], control["margin"], control["minimum"])
        != (BUDGET, MARGIN, FLOOR)
        or POLICY not in control["policies"]
        or control["native"] != tested["baseline"]
        or tested["actor"] != digest(root / "actor-screen")
        or passes["plan"] != digest(native / "settings.json")
        or len(passes["checks"]) != 3
        or sum(r["leaves"] for r in passes["checks"]) != 35
    ):
        raise ValueError("changed schedule or player")
    for record in passes["checks"]:
        f = native / record["file"]
        if digest(f) != record["sha"] or any(
            read(f)
            != read(
                root
                / "paths-native"
                / f"{record['deal']:03}-{record['seat']}-{name}.json.gz"
            )
            for name in ("actor-paths", "actor-history")
        ):
            raise ValueError("different native forecast")
    for name, h in control["source"].items():
        if digest(root / "v59" / name) != h or (
            name != "cantrip_lab.rs" and digest(HERE / name) != h
        ):
            raise ValueError("changed control " + name)
    for name, h in tested["source"].items():
        if digest(HERE / name) != h:
            raise ValueError("untested native implementation")
    trade = load(gate / "trade.json")
    if (
        trade["program"] != digest(HERE / "jepa_screen_trade.py")
        or trade["audit"] != digest(gate / "result.json")
        or load(root / "screen-38/settings.json")["code"]["jepa_path_screen.py"]
        != digest(HERE / "jepa_path_screen.py")
    ):
        raise ValueError("different screen")
    cfg = dict(
        control=digest(base / "settings.json"),
        development=control["development"],
        baseline=panel["checksums"],
        actor=tested["actor"],
        native=digest(native / "result.json"),
        study=digest(gate / "trade.json"),
        weights=digest(fit),
        models=evidence(root),
        budget=BUDGET,
        extra=LIMIT,
        margin=MARGIN,
        minimum=FLOOR,
        primary="Outright wins of Wide minus static-5 versus v115. 48 development deals in both seats. Paired bootstrap over deals. Errors and draws count as non-wins.",
        resources="Count requested boundaries on all successful samples including cached ones. Process CPU time includes play and newly computed draws only. No wall-clock speed comparison.",
        reuse="A control forecast can be reused only for the same game, seat, prefix of actions, prompt, visible input, salt and menu. No cache on validation or confirmation.",
        source={
            p.name: digest(p) for p in HERE.iterdir() if p.suffix in (".py", ".rs")
        },
    )
    manifest(out, cfg)
    return panel, load(fit)["models"][POLICY]


def replay(g, d, *, menu=None):
    # The original v115 binary has no path search or access to its result.
    h = Host(g["file"], g["pair"], "115", MODE)
    checks = {p["index"]: p for p in d["probes"]}
    seen = 0
    try:
        r = h.ask("start", g["seed"], 2)
        i = 0
        while "x" in r:
            if i >= 1800:
                r = dict(error="prompt cap")
                break
            move = r["base"]
            if i in checks:
                q = checks.pop(i)
                if (
                    r["actor"] != d["seat"]
                    or q["observation"] != fingerprint(r)
                    or q["turn"] != r["turn"]
                    or q["ask"] != r["ask"]
                ):
                    raise ValueError("different observed decision")
                if "wider" in q:
                    role, options = candidates(r)
                    if q["wider"] != role or q["choices"] != [move, *options]:
                        raise ValueError("illegal additional menu")
                p = q.get("primary") if "wider" in q else q
                if p and p["choices"] != [
                    move, *(menu(r) if menu else tempo_options(r, True))
                ]:
                    raise ValueError("different primary menu")
                seen += 1
                move = q["chosen"]
            r = h.ask("play", move)
            i += 1
    finally:
        h.close()
    if (
        checks
        or i != d["prompts"]
        or any(r.get(k) != d["end"].get(k) for k in ("winner", "turn", "life", "error"))
    ):
        raise ValueError("divergent game")
    return dict(
        prompts=i,
        menus=seen,
        outcome={k: r[k] for k in ("winner", "turn", "life", "error") if k in r},
    )


def cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.process_time() + r.ru_utime + r.ru_stime


def outcome(r):
    return int(not r["error"] and r["winner"] == r["seat"])


def boundaries(control):
    steps = 0
    for p in control["probes"]:
        for t in p["trials"]:
            if "trace" in t:
                end = np.asarray(t["trace"]["end"])
                steps += len(end) + int((~end[:, :-1]).sum())
    return steps


def run(root, out, register_only=False, follow=False):
    torch.set_num_threads(1)
    if not register_only and not (out / "settings.json").exists():
        raise ValueError("register first")
    panel, w = register(root, out)
    if register_only:
        return
    policy = Search(root, w)
    plan = digest(out / "settings.json")
    base = root / "path-duels"
    results = {}
    main, wide = [], []
    counts = Counter()
    verified = out / "verified"
    verified.mkdir(exist_ok=True)
    for i, g in enumerate(panel["games"]):
        ref = read(root / "dev" / f"{i:03}.json.gz")
        if ref["game"] != g:
            raise ValueError("different reference")
        for s in (0, 1):
            file = f"{i:03}-{s}.json.gz"
            source = base / POLICY / file
            if not source.is_file() and follow:
                print("awaiting control", i, s, flush=True)
            while not source.is_file() and follow:
                time.sleep(30)
            old = read(source)
            if old["policy"] != POLICY or old["plan"] != digest(base / "settings.json"):
                raise ValueError("changed control policy")
            oldrow = audit(old, g, s)
            check_control(old, POLICY, w)
            dest = out / file
            cache = reuse(old)
            if not dest.exists():
                start = cpu()
                host = Host(
                    g["file"], g["pair"], "115", MODE, actor=root / "actor-screen"
                )
                try:
                    d = play(
                        Watch(host, segments=True),
                        g["seed"],
                        s,
                        Wide(policy, s, cache.copy()),
                        ref,
                    )
                finally:
                    host.close()
                d.update(
                    seconds_cpu=cpu() - start,
                    plan=plan,
                    control=digest(source),
                    matchup=g,
                )
                audit(d, g, s)
                verify(d, w, cache)
                save(dest, d)
            d = read(dest)
            if d["plan"] != plan or d["control"] != digest(source):
                raise ValueError("stale benchmark")
            row = audit(d, g, s)
            work = verify(d, w, cache)
            counts.update(work)
            counts["control_boundaries"] += boundaries(old)
            counts["different"] += d["changes"] != old["changes"]
            counts["seconds_cpu"] += d["seconds_cpu"]
            wide.append(row)
            main.append(oldrow)
            print(
                "played",
                i,
                s,
                row["winner"],
                row["error"],
                d["seconds_cpu"],
                dict(work),
                flush=True,
            )
            stamp = verified / f"{i:03}-{s}.json"
            refs = dict(actor=digest("actor"), game=digest(dest), plan=plan)
            if not stamp.exists():
                check = replay(g, d)
                tmp = stamp.with_suffix(".tmp")
                tmp.write_text(json.dumps(dict(**refs, check=check), indent=2) + "\n")
                tmp.replace(stamp)
            checked = load(stamp)
            if (
                any(checked[k] != v for k, v in refs.items())
                or checked["check"]["menus"] != len(d["probes"])
                or checked["check"]["prompts"] != d["prompts"]
            ):
                raise ValueError("invalid replay marker")
            results[file] = dict(
                game=refs["game"], control=d["control"], replay=digest(stamp)
            )
            print("verified", i, s, checked["check"], flush=True)
    if len(results) != 96:
        raise ValueError("missing paired results")
    delta = [outcome(x) - outcome(y) for x, y in zip(wide, main, strict=True)]
    total = dict(
        plan=plan,
        files=results,
        wide=score(wide),
        control=score(main),
        counts=counts,
        gained=delta.count(1),
        lost=delta.count(-1),
        comparison=interval(np.asarray(delta).reshape(-1, 2).mean(1)),
    )
    (out / "result.json").write_text(json.dumps(total, indent=2) + "\n")
    print(total["wide"], total["comparison"], flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--register-only", action="store_true")
    p.add_argument("--follow", action="store_true")
    run(**vars(p.parse_args()))
