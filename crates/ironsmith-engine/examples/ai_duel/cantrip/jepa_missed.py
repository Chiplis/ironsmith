"""Offline on development deals, test alternatives that never got a valid world."""

import argparse
from collections import Counter
import json
from pathlib import Path

from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_worlds import Host, MODE, fingerprint, manifest, read, save


def missed(data):
    for p in data["probes"]:
        if p["trials"] and all("error" in t for t in p["trials"]):
            if (
                p["choices"][0] != p["chosen"]
                or len(set(p["choices"])) != len(p["choices"])
                or len(p["names"]) != len(p["choices"])
                or len(p["choices"]) < 2
            ):
                raise ValueError("expected unchanged decision with alternatives")
            yield p


def replay(host, data, probe, move):
    """Replay the actual prefix, take one action and hand both seats back to v115."""
    stop = probe["index"]
    if move not in probe["choices"]:
        raise ValueError("unscheduled move")
    moves = {m["index"]: m for m in data["changes"] if m["index"] < stop}
    moves[stop] = dict(probe, base=probe["choices"][0], choice=move)
    row = host.ask("start", data["seed"], 2)
    index = 0
    while "x" in row:
        if index >= 1800:
            row = dict(error="prompt cap")
            break
        choice = row["base"]
        if index in moves:
            m = moves.pop(index)
            if (
                data["seat"] != row["actor"]
                or fingerprint(row) != m["observation"]
                or any(m[k] != row[k] for k in ("turn", "ask", "base"))
                or not 0 <= m["choice"] < bytes.fromhex(row["x"])[4]
            ):
                raise ValueError("mismatched decision")
            choice = m["choice"]
        row = host.ask("play" if index else "finish", choice)
        index += 1
    if moves or ("error" not in row and "winner" not in row):
        raise ValueError("failed to reach and finish replay")
    return row


def classify(seat, base, alt):
    if any("error" in end or "winner" not in end for end in (base, alt)):
        return "unavailable"
    if base["winner"] == seat:
        return "kept" if alt["winner"] == seat else "harm"
    return "rescue" if alt["winner"] == seat else "unchanged"


def summarize(rows):
    result = Counter(r["result"] for r in rows)
    report = dict(alternatives=len(rows), outcomes=dict(result))
    for outcome in ("rescue", "harm"):
        group = [r for r in rows if r["result"] == outcome]
        report[outcome] = dict(
            deals=len({r["deal"] for r in group}),
            games=len({(r["deal"], r["seat"]) for r in group}),
            decisions=len({(r["deal"], r["seat"], r["index"]) for r in group}),
            by_prompt=dict(Counter(r["ask"] for r in group)),
        )
    return report


def run(root):
    src = root / "resources-segments"
    out = root / "missed-resources"
    cfg = settings("development")
    panel = root / "dev" / "settings.json"
    if (
        json.loads(panel.read_text()) != cfg
        or json.loads((src / "settings.json").read_text())["schedule"] != digest(panel)
        or json.loads((src / "result.json").read_text())["games"]
        != 2 * len(cfg["games"])
    ):
        raise ValueError("requires complete development results")
    manifest(
        out,
        dict(
            development=digest(panel),
            settings=digest(src / "settings.json"),
            actor=digest("actor"),
            model=digest("v115.json"),
            names=digest("names.json"),
            decks=digest("train.json"),
            program=digest(__file__),
            mode=MODE,
            inputs=[
                digest(src / f"{i:03}-{seat}.json.gz")
                for i in range(len(cfg["games"]))
                for seat in (0, 1)
            ],
        ),
    )
    tasks = []
    for i, game in enumerate(cfg["games"]):
        for seat in (0, 1):
            data = read(src / f"{i:03}-{seat}.json.gz")
            audit(data, game, seat)
            for n, p in enumerate(missed(data)):
                tasks.append(
                    (data["end"].get("winner") == seat, n, i, seat, game, data, p)
                )
    print(
        len(tasks),
        "decisions",
        sum(len(t[-1]["choices"]) - 1 for t in tasks),
        "alternatives",
        flush=True,
    )
    rows = []
    for k, (_, _, i, seat, game, data, p) in enumerate(
        sorted(tasks, key=lambda t: t[:4])
    ):
        ends = []
        for move in p["choices"]:
            key = [i, seat, p["index"], move, p["observation"]]
            dest = out / f"{i:03}-{seat}-{p['index']}-{move}.json.gz"
            if not dest.exists():
                host = Host(game["file"], game["pair"], "115", MODE)
                try:
                    end = replay(host, data, p, move)
                finally:
                    host.close()
                save(dest, dict(key=key, end=end))
            record = read(dest)
            if record["key"] != key:
                raise ValueError("mismatched cache entry")
            ends.append(record["end"])
        for j, alt in enumerate(ends[1:], 1):
            rows.append(
                dict(
                    deal=i,
                    seat=seat,
                    index=p["index"],
                    ask=p["ask"],
                    turn=p["turn"],
                    errors=sorted(set(t["error"] for t in p["trials"])),
                    teacher=p["names"][0],
                    alternative=p["names"][j],
                    move=p["choices"][j],
                    result=classify(seat, ends[0], alt),
                )
            )
        print(
            k + 1,
            i,
            seat,
            p["index"],
            p["ask"],
            dict(Counter(r["result"] for r in rows)),
            flush=True,
        )
    (out / "effects.json").write_text(json.dumps(rows, indent=2))
    report = dict(decisions=len(tasks), **summarize(rows))
    (out / "result.json").write_text(json.dumps(report, indent=2))
    print(report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    run(parser.parse_args().root)
