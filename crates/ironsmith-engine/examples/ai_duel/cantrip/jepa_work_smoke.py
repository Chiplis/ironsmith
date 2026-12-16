"""Exercise whole decisions, including multi-draw fallbacks. Development only."""

from pathlib import Path
import json, sys
import torch
from jepa_features import digest
from jepa_worlds import Host, MODE, read, save, manifest
from jepa_match import play, Watch, verify
from jepa_turn import TurnPlanner
from jepa_work import BoundedPilot
from jepa_work_check import enforce, put
from jepa_reconsider_duels import check_game


def smoke(a):
    torch.set_num_threads(1)
    d = a / "work-smoke-99"
    dev = a / "dev/046.json.gz"
    original = a / "resources-segments/046-0.json.gz"
    settings = a / "resources-segments/settings.json"
    cfg = json.loads(settings.read_text())["cfg"]
    enforce(
        cfg["position_sha256"] == digest(a / "position.pt"), "changed position model"
    )
    enforce(cfg["actor_sha256"] == digest(a / "actor-segments"), "changed base actor")
    actor = a / "actor-work"
    pilot = a / "work-check-96/pilot.json"
    enforce(json.loads(pilot.read_text())["actor"] == digest(actor), "unverified actor")
    control = a / "actor-extend"
    reference = a / "work-check-96/reference.json"
    enforce(
        digest(control) == json.loads(reference.read_text())["actor"],
        "unverified control",
    )
    # Reuse the completed metered trajectory only when every input matches.
    first = a / "work-smoke-96"
    previous = first / "65536.json.gz"
    limits = [65536, 0]
    src = Path(__file__).parent
    provenance = dict(
        deal=46,
        seat=0,
        limits=limits,
        source={
            p.name: digest(p) for p in src.glob("*.*") if p.suffix in (".py", ".rs")
        },
        dev=digest(dev),
        base=digest(original),
        settings=digest(settings),
        actor=digest(actor),
        checks=digest(pilot),
        replay=digest(Path("actor")),
    )
    if previous.exists():
        prior = json.loads((first / "settings.json").read_text())
        enforce(
            {k: v for k, v in prior.items() if k != "source"}
            == {k: v for k, v in provenance.items() if k != "source"},
            "changed pilot",
        )
        for k in ["jepa_work.py", "jepa_work_check.py", "forecast_work.rs"]:
            enforce(prior["source"][k] == provenance["source"][k], "changed counter", k)
        provenance.update(
            previous=digest(previous), first=digest(first / "settings.json")
        )
    provenance.update(control=digest(control), reference=digest(reference))
    manifest(d, provenance)
    ref = read(dev)
    g = ref["game"]
    enforce(g["file"] == "train.json", "development only")
    main = TurnPlanner(a, cfg)
    # The segmented baseline predates the sampler in actor-extend.
    # Compare every forecast, including errors, against an unmetered copy
    # of that same sampler. Also check the old baseline's decisions below.
    plain = d / "unmetered.json.gz"
    if not plain.exists():
        native = Host(g["file"], g["pair"], "115", MODE, actor=control)
        try:
            save(
                plain,
                play(Watch(native, segments=True), g["seed"], 0, main.new(0), ref),
            )
        finally:
            native.close()
    baseline = read(plain)
    verify(g, baseline)
    print(
        "unmetered verified", baseline["prompts"], len(baseline["probes"]), flush=True
    )
    rows = []
    for i, limit in enumerate(limits):
        file = d / f"{limit}.json.gz"
        if i == 0 and previous.exists():
            if not file.exists():
                with file.open("xb") as f:
                    f.write(previous.read_bytes())
            enforce(digest(file) == provenance["previous"], "changed previous result")
        if file.exists():
            data = read(file)
        else:
            native = Host(g["file"], g["pair"], "115", MODE, actor=actor)
            try:
                player = BoundedPilot(main.new(0), limit)
                data = play(Watch(native, segments=True), g["seed"], 0, player, ref)
                data["measured"] = player.log
                save(file, data)
                data = read(file)
            finally:
                native.close()
        enforce("winner" in data["end"] and "error" not in data["end"], "nonterminal")
        work = data["measured"]
        aborts = {r["index"] for r in work if r["exhausted"]}
        denied = {
            p["index"]
            for p in data["probes"]
            if p.get("exhausted")
            and p["chosen"] == p["choices"][0]
            and p["trials"] == []
        }
        enforce(
            len(work) > 0
            and aborts == denied
            and not aborts.intersection(c["index"] for c in data["changes"]),
            "override after exhaustion",
        )
        for r in work:
            enforce(
                r["activations"] == sum(c["activations"] for c in r["calls"]) <= limit
                and r["exhausted"] == r["calls"][-1]["exhausted"],
                "budget",
            )
        if i == 0:
            enforce(not aborts, "normal case overran")
            check_game(data, baseline)
            enforce(data["cost"] == baseline["cost"], "different simulation costs")
            old = read(original)
            diff = []
            enforce(len(data["probes"]) == len(old["probes"]), "different probe count")

            def trajectory(game):
                return dict(
                    game,
                    probes=[
                        {k: v for k, v in probe.items() if k != "trials"}
                        for probe in game["probes"]
                    ],
                )

            for p, q in zip(data["probes"], old["probes"]):
                if p["trials"] != q["trials"]:
                    diff.append(p["index"])
            # Only the historical cross-sampler comparison excludes trial data.
            check_game(trajectory(data), trajectory(old))
            print("all matched, historical trial differences", diff, flush=True)
        else:
            enforce(aborts, "no forced fallback")
        verify(g, data)
        rows.append(
            dict(
                limit=limit,
                sha=digest(file),
                decisions=len(work),
                calls=sum(len(r["calls"]) for r in work),
                peak=max(r["activations"] for r in work),
                aborts=len(aborts),
                changes=len(data["changes"]),
                prompts=data["prompts"],
                verified=True,
            )
        )
        print(rows[-1], flush=True)
    put(
        d / "result.json",
        dict(
            settings=digest(d / "settings.json"),
            plain=digest(plain),
            historical_trial_differences=diff,
            rows=rows,
        ),
    )


if __name__ == "__main__":
    smoke(Path(sys.argv[1]))
