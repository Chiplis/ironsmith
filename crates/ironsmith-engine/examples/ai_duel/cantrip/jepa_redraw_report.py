"""Measure the effect of reversing the first keep decision, on development only."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import argparse
import json
from pathlib import Path
from jepa_worlds import save, read, manifest, Host
from jepa_opening import finish, MODE
from jepa_campaign import settings
from jepa_features import digest


def run(root, workers=4):
    refs = root / "dev"
    panel = settings("development")
    if json.loads((refs / "settings.json").read_text()) != panel:
        raise ValueError("unexpected development schedule")
    out = root / "redraw-effects"
    actor = root / "actor-open"
    baseline = json.loads((root / "london" / "settings.json").read_text())
    if baseline["actor"] != digest(actor) or baseline["schedule"] != digest(
        refs / "settings.json"
    ):
        raise ValueError("expected the original development openings")
    manifest(out, dict(source=baseline, code=digest(__file__)))

    def compare(index):
        i, seat = divmod(index, 2)
        g = panel["games"][i]
        old = read(refs / f"{i:03}.json.gz")
        if old["game"] != g:
            raise ValueError("wrong development reference")
        sampled = read(root / "london" / f"{i:03}-{seat}.json.gz")
        p = sampled["probe"]
        path = out / f"{i:03}-{seat}.json.gz"
        if not path.exists():
            h = Host(g["file"], g["pair"], "115", MODE, actor=actor)
            try:
                info = h.ask("opening", g["seed"], seat)
                if info != {k: p[k] for k in ("hand", "actor", "redraw")}:
                    raise ValueError("different opening cards")
                other = finish(h, g["seed"], seat, not p["redraw"])
                if p["decision"] != p["redraw"] and other != sampled["end"]:
                    raise ValueError("different alternate finish")
                save(
                    path,
                    dict(seat=seat, game=g, teacher=old["end"], other=other, info=info),
                )
            finally:
                h.close()
        item = read(path)
        if item["game"] != g or item["seat"] != seat:
            raise ValueError("stale opening outcome")
        result = "unresolved"
        if all(item[k].get("winner") in (0, 1) for k in ("teacher", "other")):
            result = (
                ("harm" if item["teacher"]["winner"] == seat else "gain")
                if item["teacher"]["winner"] != item["other"]["winner"]
                else "same"
            )
        return ("keep" if p["redraw"] else "redraw"), result

    stats = {"keep": Counter(), "redraw": Counter()}
    with ThreadPoolExecutor(workers) as pool:
        for change, result in pool.map(compare, range(len(panel["games"]) * 2)):
            stats[change][result] += 1
    (out / "result.json").write_text(json.dumps(stats, indent=2) + "\n")
    print(stats)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=4)
    run(**vars(p.parse_args()))
