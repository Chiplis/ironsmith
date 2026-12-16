"""Check the segmented search driver's v115 prompts against archived references."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import time
from jepa_campaign import settings
from jepa_features import digest
from jepa_match import Watch
from jepa_intervene import MODE
from jepa_worlds import Host, check_root, read, manifest, save


def compare(host, ref):
    driver = Watch(host, segments=True)
    row = driver.ask("start", ref["game"]["seed"], 2)
    pauses = resumed = 0
    for i, expected in enumerate(ref["rows"]):
        if "x" not in row:
            raise ValueError(f"early exit on prompt {i}")
        check_root(expected, row)
        if i % 7 == 3 and driver.live is not None:
            resumed += int(driver.pause())
            pauses += 1
        row = driver.ask("play", row["base"])
    if "x" in row or any(
        ref["end"].get(k) != row.get(k) for k in ("turn", "winner", "life", "error")
    ):
        raise ValueError("terminal mismatch")
    return dict(prompts=len(ref["rows"]), pauses=pauses, resumed=resumed, terminal=row)


def run(root, workers):
    folder = root / "segment-test"
    actor = root / "actor-segments"
    refs = root / "dev"
    panel = settings("development")
    if panel != json.loads((refs / "settings.json").read_text()):
        raise ValueError("changed development panel")
    manifest(
        folder,
        dict(
            actor=digest(actor),
            panel=digest(refs / "settings.json"),
            code=digest(__file__),
            driver=digest(Path(__file__).with_name("jepa_match.py")),
        ),
    )

    def one(i):
        path = folder / f"{i:03}.json.gz"
        game = panel["games"][i]
        source = refs / path.name
        if not path.exists():
            ref = read(source)
            if ref["game"] != game:
                raise ValueError("wrong reference")
            start = time.monotonic()
            h = Host(game["file"], game["pair"], "115", MODE, actor=actor)
            try:
                result = compare(h, ref)
            finally:
                h.close()
            save(
                path,
                dict(
                    **result,
                    seconds=round(time.monotonic() - start, 3),
                    ref=digest(source),
                ),
            )
        record = read(path)
        if record["ref"] != digest(source):
            raise ValueError("changed reference")
        print(i, record["prompts"], record["pauses"], record["seconds"], flush=True)
        return record

    with ThreadPoolExecutor(workers) as pool:
        results = list(pool.map(one, range(len(panel["games"]))))
    report = dict(
        games=len(results),
        prompts=sum(r["prompts"] for r in results),
        pauses=sum(r["pauses"] for r in results),
        resumed=sum(r["resumed"] for r in results),
        matching_errors=sum("error" in r["terminal"] for r in results),
    )
    if not report["resumed"]:
        raise ValueError("no resolution checkpoint exercised")
    (folder / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=2)
    run(**vars(p.parse_args()))
