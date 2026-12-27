"""Plan, execute and reconcile per-card Wizards ruling scenarios."""
import argparse
import importlib
import json
import os
import subprocess
from collections import Counter
from pathlib import Path

from sync_rulings import ROOT, ruling_key
from stream_scryfall_blocks import iter_cards

OUT = ROOT / "output"
FAMILIES = Path(__file__).parent / "ruling_families"
CATALOG = ROOT / "web/ui/public/cards/index.json"


def pilots():
    prior = {}
    for suite in ("rulings", "complex_rulings"):
        path = OUT / f"{suite}-pilot.jsonl"
        if path.exists():
            for r in iter_cards(path):
                if r["status"] in ("ok", "FAILED"):
                    prior[ruling_key(r)] = dict(
                        family=suite, scenario=r["test"],
                        status="passed" if r["status"] == "ok" else "failed",
                        diagnostic=r.get("diagnostic", ""),
                    )
    return prior


def plan(snapshot, cards, families):
    previous = pilots()
    routes = {r["name"]: r["route"] for r in json.loads(CATALOG.read_text())["cards"]}
    selectors = {p.stem: importlib.import_module(f"ruling_families.{p.stem}").select
                 for p in sorted(FAMILIES.glob("*.py")) if not p.stem.startswith("_")
                 and (not families or p.stem in families)}
    if set(families) - selectors.keys():
        raise ValueError(f"Unknown families: {set(families) - selectors.keys()}")
    by_id = {c["oracle_id"]: c for c in iter_cards(cards) if c.get("oracle_id")}
    ledger = {}
    jobs = {}
    for i, row in enumerate(iter_cards(snapshot), 1):
        if row["source"] != "wotc":
            raise ValueError("Expected joined Wizards snapshot")
        row["id"] = i
        row["checks"] = []
        ledger[i] = row
        oid = row["oracle_id"]
        if oid not in by_id:
            row["status"] = "outside_catalog"
            continue
        card = by_id[oid]
        if row["card"] != card["name"]:
            raise ValueError(f"Stale card name at {i}")
        if ruling_key(row) in previous:
            row["checks"].append(previous[ruling_key(row)])
            continue
        for family, select in selectors.items():
            scenario = select(row, card)
            if not scenario:
                continue
            if not isinstance(scenario, str):
                raise ValueError((family, scenario))
            names = [f["name"] for f in card.get("card_faces") or [card]]
            job = jobs.setdefault(oid, dict(name=card["name"], faces=names,
                    route=routes.get(names[0]) or routes.get(card["name"]), cases=[]))
            job["cases"].append(dict(id=i, comment=row["comment"], family=family, scenario=scenario))
            row["checks"].append(dict(family=family, scenario=scenario, status="missing"))
    return ledger, jobs


def reconcile(ledger, results):
    for result in results:
        row = ledger[result["id"]]
        check, = [c for c in row["checks"] if c["family"] == result["family"]
                  and c["scenario"] == result["scenario"]]
        if check["status"] != "missing":
            raise ValueError(f"Duplicate result {result}")
        check.update(result)
    for row in ledger.values():
        if row.get("status") == "outside_catalog":
            continue
        statuses = {c["status"] for c in row["checks"]}
        row["status"] = next((s for s in ("failed", "fixture_error", "missing", "passed")
                              if s in statuses), "unassigned")


def write_rows(path, rows):
    with path.open("w", encoding="utf-8") as out:
        for r in rows:
            print(json.dumps(r, ensure_ascii=False), file=out)


def run(path, raw):
    cmd = ["cargo", "test", "-p", "ironsmith-engine", "--test", "rulings_corpus",
           "--", "--ignored", "--nocapture"]
    with raw.open("w") as out, subprocess.Popen(cmd, cwd=ROOT,
            env=dict(os.environ, RULINGS_PLAN=str(path.resolve())),
            stdout=subprocess.PIPE, text=True) as proc:
        for line in proc.stdout:
            if line.startswith("RULING_RESULT "):
                out.write(line.removeprefix("RULING_RESULT "))
                out.flush()
            else:
                print(line, end="", flush=True)
    return proc.returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--snapshot", type=Path, default=OUT / "wotc-rulings-20261227.jsonl")
    parser.add_argument("--cards", type=Path, default=ROOT / "cards.json")
    parser.add_argument("--family", action="append", default=[])
    parser.add_argument("--out", type=Path, default=OUT / "rulings-corpus")
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    ledger, jobs = plan(args.snapshot, args.cards, args.family)
    args.out.mkdir(parents=True, exist_ok=True)
    plan_file = args.out / "plan.jsonl"
    raw = args.out / "observed.jsonl"
    write_rows(plan_file, jobs.values())
    print("Selected", Counter(x["family"] for j in jobs.values() for x in j["cases"]), flush=True)
    code = 0
    if not args.plan_only:
        code = run(plan_file, raw)
    reconcile(ledger, [] if args.plan_only else iter_cards(raw))
    write_rows(args.out / "ledger.jsonl", ledger.values())
    counts = Counter(x["status"] for x in ledger.values())
    print(counts)
    return code or int(not args.plan_only and any(counts[s] for s in ("failed", "missing", "fixture_error")))


if __name__ == "__main__":
    raise SystemExit(main())
