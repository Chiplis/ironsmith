"""Replay exact v115 training prefixes. Judge visible alternatives on fresh worlds."""

from pathlib import Path
import json, sys
from collections import Counter
import torch
from jepa_breadth import options
from jepa_frontier import check, load
from jepa_features import digest
from jepa_match import Watch
from jepa_path_player import encode, MARGIN, FLOOR
from jepa_extension_player import sample
from jepa_resample import query, verify, FIVE, SELECTIVE
from jepa_views import evidence, Views
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, check_root, read, save, manifest, fingerprint

HERE = Path(__file__).resolve().parent


def register(a):
    folder = a / "resample-panel"
    result = load(folder / "result.json")
    check(
        result["program"] == digest(folder / "settings.json")
        and result["schedule"] == digest(folder / "deals/settings.json"),
        "modified panel",
    )
    setup = load(folder / "deals/settings.json")
    cases = setup["cases"]
    check(
        setup["input"] == result["program"]
        and len(cases) == result["deals"]
        and sum(len(x["queries"]) for x in cases) == result["requests"],
        "missing cases",
    )
    fixed = load(a / "path-duels/settings.json")
    gated = load(a / "triage-dev/settings.json")
    selective = load(a / "extend-dev/settings.json")
    old = load(folder / "settings.json")
    for f, h in old["names"].items():
        check(h == digest(f) == fixed["baseline"][f], "changed v115 environment")
    for f, h in {**gated["source"], **old["code"]}.items():
        check(h == digest(HERE / f), "changed player code " + f)
    check(
        gated["models"] == fixed["models"] == evidence(a)
        and gated["actor"] == selective["actor"] == digest(a / "actor-extend")
        and MODE == fixed["mode"] == selective["mode"],
        "changed evaluator",
    )
    check(
        gated["controller"] == digest(a / "extension/weights/settings.json")
        and gated["screen"] == digest(a / "triage/weights/settings.json")
        and fixed["weights"] == digest(a / "path-fit-38/weights/settings.json"),
        "changed weights",
    )
    check(
        (fixed["margin"], fixed["minimum"], fixed["required"], fixed["attempts"])
        == (gated["margin"], gated["floor"], gated["required"], gated["attempts"])
        == (MARGIN, FLOOR, 2, 4),
        "different voting rules",
    )
    check(
        gated["control"] == SELECTIVE
        and FIVE in fixed["policies"]
        and gated["policy"] == "switch-9",
        "different policies",
    )
    weights = dict(
        controller=load(a / "extension/weights/settings.json")["model"],
        screen=load(a / "triage/weights/settings.json")["rules"]["switch"],
        fixed=load(a / "path-fit-38/weights/settings.json")["models"][FIVE],
    )
    manifest(
        a / "resample",
        dict(
            panel=digest(folder / "result.json"),
            cases=result["schedule"],
            actor=gated["actor"],
            models=gated["models"],
            sources={
                name: digest(HERE / name)
                for name in (
                    "jepa_resample.py",
                    "jepa_resample_panel.py",
                    "jepa_resample_run.py",
                    "test_jepa_resample.py",
                )
            },
            frozen={
                k: digest(a / k / "settings.json")
                for k in ("path-duels", "extend-dev", "triage-dev")
            },
            primary="Net realized rescues on the original 2388 training pairs, using two conditioned draws for each nonzero difference. Compare switch screen on broader list against selective depth on original list. No new training or full-game estimate.",
            secondary="Fixed five versus selective with identical eligibility. Selective with all eligible moves versus screened. Include unavailability, insufficient support, cap stops, harm, distinct deals, and 95% intervals resampling all unordered matchup groups including zeros.",
            protocol="All complete teacher prefixes must match. Alternate v115 and one recorded action only. Draw stream is a function of the visible prompt. Shared native checkpoints. Retain v115 after up to four attempts or early rejection. Original moves only between probes. Repeat the first successful shared draw directly for each policy as an implementation check.",
            cost="Shared process plus child CPU seconds including prefix generation, direct checks, actor startup and rejected samples. No per-policy speed comparison.",
        ),
    )
    return cases, weights


def confirm(host, encoder, row, result, weights):
    """Compare the shared trace with independent native requests at this prompt."""
    for event in result["samples"]:
        if "error" in event:
            continue
        check(set(event["traces"]) == {FIVE, SELECTIVE}, "missing shared draw")
        salt = event["salt"]
        actual = event["traces"]
        s, t = row["actor"], row["turn"]
        reply = host.ask("paths", salt, result["choices"], 5, {})
        check("error" not in reply, "independent fixed sample missing")
        expected = encode(encoder, reply, t, s, 2)
        for k, v in expected.items():
            check(actual[FIVE][k] == v, "different five-turn prediction")
        other = sample(
            host, encoder, s, t, result["choices"], salt, weights["controller"]
        )
        check(actual[SELECTIVE] == other, "different selective continuation")
        return dict(
            observation=result["observation"],
            salt=salt,
            depths={k: len(v["x"][0]) for k, v in actual.items()},
        )
    return None


def process(a, case, plan, encoder, weights, repeat):
    f = a / "card-games-0" / f'{case["file"]:04}.json.gz'
    check(digest(f) == case["sha"], "wrong reference")
    ref = read(f)[case["position"]]
    check(
        ref["seed"] == case["seed"] and ref["pair"] == case["pair"],
        "wrong starting state",
    )
    targets = {r["index"]: r for r in case["queries"]}
    check(len(targets) == len(case["queries"]), "duplicate prompt")
    evidence = []
    start = cpu()
    extra = None
    native = Host("train.json", case["pair"], "115", MODE, actor=a / "actor-extend")
    try:
        h = Watch(native, segments=True)
        row = h.ask("start", case["seed"], 2)
        for i in range(max(targets) + 1):
            check("x" in row, "missing teacher prompt")
            check_root(ref["rows"][i], row)
            if i in targets:
                q = targets[i]
                base, alt = q["choices"]
                main, _, _, broad = options(row)
                check(
                    row["base"] == base
                    and q["obs"] == fingerprint(row)
                    and row["turn"] == q["turn"]
                    and row["actor"] == q["seat"]
                    and row["ask"] == q["ask"]
                    and (alt in main) == q["primary"]
                    and (alt in broad) == q["broad"],
                    "different observed alternatives",
                )
                record = query(h, encoder, row, alt, weights)
                verify(record, weights)
                if repeat and extra is None:
                    extra = confirm(h, encoder, row, record, weights)
                evidence.append(dict(index=i, id=q["id"], record=record))
            if i != max(targets):
                row = h.ask("play", row["base"])
    finally:
        native.close()
    return dict(plan=plan, results=evidence, repeat=extra, seconds_cpu=cpu() - start)


def audit(case, record, plan, weights):
    check(record["plan"] == plan and record["seconds_cpu"] >= 0, "changed run")
    for q, response in zip(case["queries"], record["results"], strict=True):
        r = response["record"]
        check(
            q["id"] == response["id"]
            and q["index"] == response["index"]
            and q["choices"] == r["choices"]
            and q["obs"] == r["observation"],
            "misplaced record",
        )
        verify(r, weights)


def run(a, register_only):
    torch.set_num_threads(1)
    out = a / "resample"
    check(register_only or (out / "settings.json").is_file(), "register before play")
    cases, weights = register(a)
    if register_only:
        return
    plan = digest(out / "settings.json")
    encoder = Views(a)
    stats = Counter()
    checked = None
    files = {}
    elapsed = 0.0
    for i, case in enumerate(cases):
        p = out / f"{i:03}.json.gz"
        if not p.exists():
            r = process(a, case, plan, encoder, weights, checked is None)
            save(p, r)
        r = read(p)
        audit(case, r, plan, weights)
        files[p.name] = digest(p)
        if r["repeat"]:
            check(checked is None, "unexpected repeated draw")
            checked = r["repeat"]
            print("verified direct simulations", checked, flush=True)
        for item in r["results"]:
            stats[item["record"]["arms"][SELECTIVE]["status"]] += 1
        elapsed += r["seconds_cpu"]
        print(
            i + 1,
            len(cases),
            sum(stats.values()),
            dict(stats),
            round(elapsed, 2),
            flush=True,
        )
    check(checked is not None, "no native comparison")
    report = dict(
        plan=plan,
        files=files,
        repeat=checked,
        cpu_seconds=elapsed,
        requests=sum(stats.values()),
    )
    (out / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
