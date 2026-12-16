"""Consume only the two completed replay reports of the identified v107 run."""

from pathlib import Path
import hashlib, json, time
import jepa_campaign_report

PLAN = "249ad004b23ace7c35b520bbc0787cc4cc11ed0d8967a5a69bf1a2477a176e9a"


def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def validate(root):
    p = root / "guide-pair-source/settings.json"
    if sha(p) != PLAN:
        raise ValueError("expected original replay input hashes")
    config = json.loads(p.read_text())
    if config["initial_size"] or config["log"] != "paired-guide-107.log":
        raise ValueError("unexpected replay stream")
    for path, h in config["files"].items():
        if sha(root / path) != h:
            raise ValueError("changed replay input " + path)
    if any(sha(k) != h for k, h in config["native"].items()):
        raise ValueError("native inputs changed")
    if (
        sha(jepa_campaign_report.__file__)
        != config["files"]["v81/jepa_campaign_report.py"]
    ):
        raise ValueError("different audit code")
    return config


def extract(log, configs):
    lines = log.splitlines()
    if (
        len(lines) < 5
        or not lines[2].startswith("Traceback (most recent call last):")
        or lines[-1] != "KeyError: 'matchup'"
        or not any("v107/jepa_guide_report.py" in s for s in lines[3:])
        or not any('a["matchup"] != b["matchup"]' in s for s in lines[3:])
    ):
        raise ValueError(
            "expected both native reports and only the legacy matchup error"
        )
    reports = [json.loads(lines[j]) for j in (0, 1)]
    for r, h in zip(reports, configs, strict=True):
        if (
            r["config"] != h
            or r["split"] != "validation"
            or r["games"] != 118
            or r["native_replays"] != 118
            or r["outcomes"].get("errors", 0)
        ):
            raise ValueError("incomplete native validation replay")
    return reports


def recover(root, follow):
    config = validate(root)
    log = root / config["log"]
    while True:
        text = log.read_text()
        if not follow or (
            "Traceback" in text
            and text.rstrip().splitlines()[-1][:1].isalpha()
            and "Error:" in text.rstrip().splitlines()[-1]
        ):
            break
        if text.count("\n") > 2 and "Traceback" not in text:
            raise ValueError("unrecognized replay stream")
        time.sleep(45)
    reports = extract(
        text,
        [
            config["files"][k + "/settings.json"]
            for k in ("guide-long", "guide-control-check")
        ],
    )
    if config != validate(root) or text != log.read_text():
        raise ValueError("replay records changed")
    return reports, dict(
        legacy_inputs=PLAN,
        legacy_log=sha(log),
        adapter=sha(__file__),
        scope="The original v107 comparison failed when reading missing matchup fields after both native replay reports. Recomputed validation records and checked both emitted audits before joining by unique seed and seat.",
    )
