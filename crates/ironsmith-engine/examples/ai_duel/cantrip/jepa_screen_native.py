"""Compare a paused rollout against the original archived independent simulations."""

import json
import sys
from pathlib import Path
from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_match import Watch
from jepa_path_native import CASES, check
from jepa_worlds import read, save, Host, MODE, manifest


def load(p):
    return json.loads(p.read_text())


def resume(h, salt, first):
    if first.get("stopped") != "paused" or len(first["boundaries"]) != 1:
        raise ValueError("expected one pending boundary")
    more = h.ask("path_finish", salt)
    if "error" in more:
        raise ValueError(more["error"])
    return dict(
        boundaries=first["boundaries"] + more["boundaries"], stopped=more["stopped"]
    )


class Paused:
    def __init__(self, host, test_stale):
        self.w = Watch(host, segments=True)
        self.check = test_stale

    def ask(self, cmd, *args):
        if cmd != "paths":
            return self.w.ask(cmd, *args)
        salt = args[0]
        no = dict(error="no pending path")
        first = self.w.ask("path_begin", *args)
        if "error" in first:
            if self.w.ask("path_finish", salt) != no:
                raise ValueError("failed begin left stale work")
            return first
        full = resume(self.w, salt, first)
        if self.w.ask("path_finish", salt) != no:
            raise ValueError("continued twice")
        if self.check:
            if (
                self.w.ask("path_begin", *args) != first
                or self.w.ask("path_finish", salt + 1)
                != dict(error="different path sample")
                or self.w.ask("path_finish", salt) != no
            ):
                raise ValueError("wrong salt accepted")
            if (
                self.w.ask("path_begin", *args) != first
                or self.w.ask("path_begin", salt, args[1], 1, {})
                != dict(error="missing deeper path")
                or self.w.ask("path_finish", salt) != no
            ):
                raise ValueError("stale sample survived another request")
        return full


def run(root, out):
    actor = root / "actor-screen"
    panel = settings("development")
    base = root / "paths-native"
    source = root / "resources-segments"
    a = load(base / "result.json")
    spec = load(base / "settings.json")
    if (
        a["settings"] != digest(base / "settings.json")
        or spec["config"] != digest(source / "settings.json")
        or spec["teacher"] != digest("v115.json")
        or panel != load(root / "dev/settings.json")
        or spec["cases"] != list(map(list, CASES))
        or len(a["checks"]) != len(CASES)
    ):
        raise ValueError("different native fixtures")
    manifest(
        out,
        dict(
            actor=digest(actor),
            schedule=digest(root / "dev/settings.json"),
            baseline=digest(base / "result.json"),
            source={
                name: digest(Path(__file__).with_name(name))
                for name in (
                    "jepa_screen_native.py",
                    "jepa_path_native.py",
                    "jepa_match.py",
                    "cantrip_lab.rs",
                    "coach.rs",
                )
            },
        ),
    )
    records = []
    for seq, ((i, s, p), info) in enumerate(zip(CASES, a["checks"], strict=True)):
        g = panel["games"][i]
        ref = read(source / f"{i:03}-{s}.json.gz")
        audit(ref, g, s)
        result = out / f"{i:03}-{s}.json.gz"
        if not result.exists():
            host = Host(g["file"], g["pair"], "115", MODE, actor=actor)
            try:
                rec = check(Paused(host, seq == 0), ref, s, p, True)
            finally:
                host.close()
            save(result, rec)
        data = read(result)
        if len(info["files"]) != 2 or (info["deal"], info["seat"], info["prompt"]) != (
            i,
            s,
            p,
        ):
            raise ValueError("missing references")
        for name, h in info["files"].items():
            f = base / f"{i:03}-{s}-{name}.json.gz"
            if digest(f) != h or data != read(f):
                raise ValueError("different staged forecast")
        records.append(
            dict(
                deal=i,
                seat=s,
                prompt=p,
                leaves=sum(map(len, data["boundaries"])),
                file=result.name,
                sha=digest(result),
            )
        )
        print(records[-1], flush=True)
    (out / "result.json").write_text(
        json.dumps(dict(plan=digest(out / "settings.json"), checks=records), indent=2)
        + "\n"
    )


if __name__ == "__main__":
    run(*map(Path, sys.argv[1:]))
