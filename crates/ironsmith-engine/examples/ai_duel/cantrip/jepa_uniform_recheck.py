"""Verify all completed uniform development paths without editing the original results."""

from tempfile import TemporaryDirectory
from pathlib import Path
import json, sys, os
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_campaign_report import run
import jepa_campaign_report
from jepa_hand_divergence import run as analyze


def verify(a):
    base = a / "resources-segments"
    out = a / "uniform-recheck"
    names = ["settings.json", "result.json"] + [
        f"{i:03}-{s}.json.gz" for i in range(48) for s in (0, 1)
    ]
    paths = [
        "dev/settings.json",
        "hand-dev/audit.json",
        "resources-segments/audit.json",
        "v90/jepa_campaign_report.py",
        "v117/jepa_hand_divergence.py",
        "v117/test_jepa_hand_divergence.py",
    ] + ["resources-segments/" + n for n in names]
    inputs = {k: digest(a / k) for k in paths}
    check(
        inputs["v90/jepa_campaign_report.py"] == digest(jepa_campaign_report.__file__),
        "different replay code",
    )
    settings = load(a / "dev/settings.json")
    check(
        all(digest(k) == v for k, v in settings["checksums"].items())
        and settings["split"] == "development",
        "unfrozen actor",
    )
    manifest(
        out, dict(inputs=inputs, program=digest(__file__), native=settings["checksums"])
    )
    print("Starting 96-seat uniform audit", flush=True)
    with TemporaryDirectory() as tmp:
        path = Path(tmp)
        for name in names:
            (path / name).symlink_to((base / name).resolve())
        run(a / "dev", path, 1, True)
        result = load(path / "audit.json")
    original = load(base / "audit.json")
    check(
        all(
            result[k] == original[k]
            for k in ("outcomes", "config", "mean", "by_seat", "by_format", "changes")
        )
        and result["native_replays"] == 95,
        "failed audit",
    )
    check(all(digest(a / k) == v for k, v in inputs.items()), "input drift")
    p = out / "audit.json"
    r = dict(plan=digest(out / "settings.json"), audit=result)
    if p.exists():
        check(load(p) == r, "changed replay")
    else:
        temp = out / f"new-{os.getpid()}.tmp"
        temp.write_text(json.dumps(r, indent=2) + "\n")
        temp.replace(p)
    analyze(a)


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
