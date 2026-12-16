"""Check interrupted nine-turn forecasts against the archived independent actor."""

from pathlib import Path
import sys, json
from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_frontier import check, load
from jepa_match import Watch
from jepa_path_native import CASES
from jepa_worlds import Host, MODE, read, save, manifest, fingerprint


def staged(host, salt, moves, negative=False):
    def begin():
        return host.ask("path_begin", salt, moves, 9, {})

    first = begin()
    check(
        first.get("stopped") == "paused" and len(first["boundaries"]) == 1,
        "expected first boundary",
    )
    if negative:
        for s, n, reason in (
            (salt, 1, "invalid path checkpoint"),
            (salt, 10, "invalid path checkpoint"),
            (salt + 1, 3, "different path sample"),
        ):
            check(host.ask("path_until", s, n) == dict(error=reason), "wrong guard")
            check(
                host.ask("path_finish", salt) == dict(error="no pending path"),
                "stale continuation",
            )
            check(begin() == first, "non-deterministic first boundary")
    layers = first["boundaries"].copy()
    costs = [first["work"]]
    for depth in (3, 5, 9):
        next_part = (
            host.ask("path_until", salt, depth)
            if depth < 9
            else host.ask("path_finish", salt)
        )
        check("error" not in next_part, "broken resume")
        layers.extend(next_part["boundaries"])
        check(
            all(
                0 <= a <= b <= 160
                for a, b in zip(costs[-1], next_part["work"], strict=True)
            )
            and len(next_part["work"]) == len(moves),
            "work budget changed",
        )
        costs.append(next_part["work"])
        check(
            len(layers) == depth
            and next_part["stopped"] == ("paused" if depth < 9 else None),
            "incomplete fixture",
        )
    check(
        host.ask("path_finish", salt) == dict(error="no pending path"),
        "reusable sample",
    )
    return layers, costs


def position(h, ref, case, n):
    row = h.ask("start", ref["seed"], 2)
    changes = {m["index"]: m for m in ref["changes"]}
    for j in range(n):
        choice = row["base"]
        if j in changes:
            m = changes[j]
            check(
                row["actor"] == case["seat"]
                and fingerprint(row) == m["observation"]
                and m["base"] == choice,
                "wrong move",
            )
            choice = m["choice"]
        row = h.ask("play", choice)
    check(
        row["actor"] == case["seat"]
        and fingerprint(row) == case["observation"]
        and row["base"] == case["choices"][0],
        "wrong prompt",
    )


def run(a):
    out = a / "extension-native"
    source = a / "paths-native"
    old = load(source / "settings.json")
    old_result = load(source / "result.json")
    panel = settings("development")
    check(
        load(a / "dev/settings.json") == panel
        and old_result["settings"] == digest(source / "settings.json")
        and old["actors"]["actor-history"] == digest(a / "actor-history"),
        "changed fixtures",
    )
    manifest(
        out,
        dict(
            base=digest(source / "result.json"),
            actor=digest(a / "actor-extend"),
            independent=digest(a / "actor-history"),
            code={
                k: digest(Path(__file__).with_name(k))
                for k in (
                    "cantrip_lab.rs",
                    "jepa_extension_native.py",
                    "jepa_path_native.py",
                    "jepa_match.py",
                )
            },
            cases=list(map(list, CASES)),
        ),
    )
    results = []
    for seq, ((i, s, p), info) in enumerate(
        zip(CASES, old_result["checks"], strict=True)
    ):
        g = panel["games"][i]
        ref = read(a / "resources-segments" / f"{i:03}-{s}.json.gz")
        audit(ref, g, s)
        fixture = source / f"{i:03}-{s}-actor-history.json.gz"
        check(
            info["files"]["actor-history"] == digest(fixture),
            "changed independent prefix",
        )
        case = read(fixture)
        f = out / f"{i:03}-{s}.json.gz"
        if not f.exists():
            draws = []
            for actor in ("actor-extend", "actor-history"):
                host = Host(g["file"], g["pair"], "115", MODE, actor=a / actor)
                try:
                    w = Watch(host, segments=True)
                    position(w, ref, case, p)
                    if actor == "actor-extend":
                        layers, costs = staged(
                            w, case["salt"], case["choices"], seq == 0
                        )
                        check(
                            layers[:5] == case["boundaries"], "earlier forecast changed"
                        )
                    else:
                        for j in range(5, 9):
                            branch = w.ask(
                                "opposed", case["salt"], case["choices"], j, {}
                            )
                            check(
                                isinstance(branch, list) and branch == layers[j],
                                "independent forecast mismatch",
                            )
                            draws.append(branch)
                finally:
                    host.close()
            save(
                f,
                dict(
                    layers=layers, independent=draws, costs=costs, case=digest(fixture)
                ),
            )
        data = read(f)
        check(
            data["case"] == digest(fixture)
            and len(data["layers"]) == 9
            and data["layers"] == case["boundaries"] + data["independent"],
            "incomplete record",
        )
        results.append(
            dict(
                file=f.name,
                sha=digest(f),
                leaves=sum(map(len, data["layers"])),
                costs=data["costs"],
                terminal=sum(
                    "winner" in state for layer in data["layers"] for state in layer
                ),
            )
        )
        print(results[-1], flush=True)
    (out / "result.json").write_text(
        json.dumps(dict(plan=digest(out / "settings.json"), checks=results), indent=2)
        + "\n"
    )


if __name__ == "__main__":
    run(Path(sys.argv[1]))
