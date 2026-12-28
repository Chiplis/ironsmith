"""Combine dated ruling runs for one snapshot, retaining the latest result per check."""

import argparse
import os
from collections import Counter, defaultdict
from pathlib import Path
from rulings_browser import write_browser
from ruling_notes import non_gameplay, source_issue
from rulings_corpus import OUT, pilots, write_rows
from stream_scryfall_blocks import iter_cards
from sync_rulings import ROOT, ruling_key


# Keep the assertion and its raw outcome. These scenarios deliberately test
# historical wording that conflicts with newer rulings or local Oracle text.
CONFLICTS = {
    ("animatedlands", "historical:zero"): "The later City of Shadows ruling excludes zero output from tap-for-mana triggers.",
    ("alternativeprices", "historical:egg"): "Current Egg abilities require instant timing, excluding activation during payment.",
    ("modal", "no-transform"): "The newer transform ruling permits a permanent destination.",
    ("licid", "flash"): "The current sacrifice clause depends on timing, regardless of flash source.",
    ("afterdeath", "historical:investigator"): "Current text triggers only once per turn.",
}


def conflict_reason(check):
    key = (check["family"], check["scenario"])
    if key == ("animatedlands", "historical:zero") and (
        "historical Overabundance ruling" not in check.get("diagnostic", "")
    ):
        return None
    if (key == ("beecha", "second") and
            "historical Back from the Brink transform restriction" in check.get("diagnostic", "")):
        return "CR 707.8a gives the new token both faces of the exiled double-faced card."
    if (key == ("dogwoodc", "old") and
            "historical card-copy exception" in check.get("diagnostic", "")):
        return "Current Conjurer's Ban restricts spells by name, including spells cast from copies."
    if (key == ("quincee", "historical:stone") and
            "historical optional reduction" in check.get("diagnostic", "")):
        return "Stone Calendar's current cost reduction is mandatory."
    if (key == ("dogwoodf", "historical:mill") and
            "historical ruling requires a mana ability" in check.get("diagnostic", "")):
        return "Deranged Assistant mills as a cost. Current CR 605.1a excludes it from mana abilities."
    return CONFLICTS.get(key)


def conflict_only(row):
    failures = [c for c in row["checks"] if c["status"] == "failed"]
    return bool(failures) and all(conflict_reason(c) for c in failures)


def status(checks):
    statuses = {c["status"] for c in checks}
    if unknown := statuses - {"failed", "fixture_error", "missing", "unsupported", "passed"}:
        raise ValueError(f"Unknown outcomes: {unknown}")
    return next((s for s in ("failed", "fixture_error", "missing", "unsupported", "passed")
                 if s in statuses), "unassigned")


def scope(check):
    """Conservative evidence labels. Access alone cannot establish correctness."""
    if check["status"] == "unsupported":
        return "unsupported"
    if check["status"] not in ("passed", "failed"):
        return "incomplete"
    if check["family"] == "physicalcard":
        return "control"
    if check["scenario"].startswith(("shared:", "representative_")):
        return "shared"
    if check["family"] == "partners_deck":
        return "deck_validation"
    if "subject_accessed" in check:
        return "subject_read" if check["subject_accessed"] else "shared"
    return "unclassified"


def collect(snapshot, runs):
    rows = {}
    prior = pilots()
    for i, row in enumerate(iter_cards(snapshot), 1):
        if row["source"] != "wotc":
            raise ValueError("Only joined Wizards snapshots supported")
        row.update(id=i, checks={})
        rows[i] = row
        pilot = prior.get(ruling_key(row))
        if pilot:
            row["checks"][pilot["family"]] = pilot
    for path in runs:
        for observed in iter_cards(path / "ledger.jsonl"):
            row = rows[observed["id"]]
            if ruling_key(observed) != ruling_key(row) or observed["card"] != row["card"]:
                raise ValueError(f"Snapshot mismatch in {path} at {row['id']}")
            for check in observed["checks"]:
                family = check["family"]
                if family not in ("rulings", "complex_rulings"):
                    row["checks"][family] = dict(check, run=path.name)
    for row in rows.values():
        row["checks"] = list(row["checks"].values())
        for check in row["checks"]:
            check["scope"] = scope(check)
            if reason := conflict_reason(check):
                check["ruling_conflict"] = reason
        if not row["card"]:
            row["status"] = "outside_catalog"
        elif any(c["status"] in ("missing", "fixture_error") for c in row["checks"]):
            row["status"] = next(c["status"] for c in row["checks"] if c["status"] in ("missing", "fixture_error"))
        elif reason := source_issue(row):
            row.update(status="source_issue", reason=reason)
        elif (reason := non_gameplay(row)) and all(c["status"] in ("passed", "unsupported") for c in row["checks"]):
            row.update(status="non_gameplay", reason=reason)
        else:
            row["status"] = status(row["checks"])
        yield row


def summarize(rows):
    by_card = defaultdict(Counter)
    for r in rows:
        if r["card"]:
            by_card[r["oracle_id"]][r["status"]] += 1
    return {
        "rows": Counter(r["status"] for r in rows),
        "historical_only_failures": sum(conflict_only(r) for r in rows),
        "check_scope": Counter(scope(c) for r in rows for c in r["checks"]),
        "shared_only_rows": sum(bool(r["checks"]) and
                                all(scope(c) == "shared" for c in r["checks"]) for r in rows),
        "catalog_cards": len(by_card),
        "cards_with_executed_checks": len({
            r["oracle_id"] for r in rows if r["card"] and any(
                c["status"] in ("passed", "failed", "unsupported") for c in r["checks"])
        }),
        "cards_with_observations": sum(bool(c["passed"] or c["failed"]) for c in by_card.values()),
        "cards_with_no_unassigned_gameplay_rows": sum(
            bool(c["passed"] or c["failed"]) and not (c["missing"] or c["unassigned"] or c["fixture_error"] or c["source_issue"] or c["unsupported"])
            for c in by_card.values()
        ),
    }


def card_index(rows):
    """One entry per in-catalog Oracle ID, even for cards with no observations."""
    cards = defaultdict(list)
    for r in rows:
        if r["card"]:
            cards[r["oracle_id"]].append(r)
    for oid, group in sorted(cards.items(), key=lambda pair: (pair[1][0]["card"], pair[0])):
        outcomes = defaultdict(list)
        for r in group:
            outcomes[r["status"]].append(r["id"])
        yield dict(oracle_id=oid, card=group[0]["card"], rulings=len(group),
                   outcomes=outcomes,
                   historical_only=[r["id"] for r in group if conflict_only(r)],
                   shared_only=[r["id"] for r in group if r["checks"] and
                                all(scope(c) == "shared" for c in r["checks"])])


def failure_groups(rows):
    """Group reproducible inputs, without equating assertions with engine bugs."""
    groups = defaultdict(list)
    for row in rows:
        for check in row["checks"]:
            if check["status"] != "failed":
                continue
            parts = check["scenario"].removeprefix("shared:").split(":")
            scenario = parts[0]
            diagnostic = check.get("diagnostic", "").partition("\n")[0]
            groups[check["family"], scenario, diagnostic].append((row, check))
    for (family, scenario, diagnostic), records in sorted(groups.items()):
        exemplar, check = records[0]
        yield dict(family=family, scenario=scenario, diagnostic=diagnostic,
                   example_card=exemplar["card"], example_id=exemplar["id"],
                   example_detail=check.get("diagnostic", ""), count=len(records),
                   ids=[r["id"] for r, _ in records],
                   scopes=Counter(scope(c) for _, c in records))


def write_overview(out, rows, summary):
    """Index the raw reproductions separately from the reviewers' conclusions."""
    src = ROOT / "crates/ironsmith-engine/tests/rulings_corpus"
    write_browser(out, rows, src)
    failed = defaultdict(list)
    for r in rows:
        for c in r["checks"]:
            if c["status"] == "failed":
                failed[c["family"]].append(r)
    counts = summary["rows"]
    measured = counts["passed"] + counts["failed"]
    with (out / "overview.md").open("w", encoding="utf-8") as f:
        def line(s=""):
            print(s, file=f)

        line("# Wizards ruling results")
        line()
        line(f"{measured:,} card–ruling pairs have a pass or failure across "
             f"{summary['cards_with_observations']:,} of {summary['catalog_cards']:,} cards. "
             f"{summary['shared_only_rows']:,} pairs have only shared mechanic checks. "
             f"Including controls and unsupported scenarios, checks ran for "
             f"{summary['cards_with_executed_checks']:,} cards. "
             "Each assertion covers a specific interaction. Additional clauses may remain untested.")
        line()
        line("| Outcome | Card–ruling pairs |")
        line("| --- | ---: |")
        for s, n in sorted(counts.items()):
            line(f"| {s.replace('_', ' ')} | {n:,} |")
        line()
        line("The [card index](cards.jsonl) groups snapshot row numbers by outcome for each "
             "Oracle ID. Historical and shared flags describe subsets of those rows.")
        line()
        if counts["non_gameplay"]:
            line("[Non-gameplay notes](non_gameplay.jsonl) have no enforceable game-state claim. "
                 "The ledger retains the reason and any accompanying control.")
            line()
        if counts["source_issue"]:
            line("[Source issues](source_issues.jsonl) include blank rulings and apparent assignment "
                 "errors. Diagnostic controls stay in the ledger and do not count as passes.")
            line()
        if counts["unsupported"]:
            line("The [unsupported cases](unsupported.jsonl) cover unavailable actions, "
                 "obsolete rules or claims outside the game model. A setup or control can run without verifying the full claim.")
            line()
        line("## Failed checks by family")
        line()
        line("[Search checks by card, family or snapshot row](checks.html) in the offline index.")
        line()
        line(f"On {summary['historical_only_failures']:,} pairs all failed checks exercise "
             "[historical wording](historical.jsonl) that conflicts with newer rulings "
             "or the local Oracle text. The table includes these failures.")
        line()
        line("One issue can affect many cards, and multiple checks may address one ruling. "
             "The counts include conflicting historical rulings and test setup issues. "
             "Review notes describe the run in which each issue was investigated. "
             "Use the [latest diagnostics](failure_groups.jsonl) for current counts and examples.")
        line()
        line("| Family | Failed checks | Example | Snapshot row | Review |")
        line("| --- | ---: | --- | ---: | --- |")
        for family, records in sorted(failed.items(), key=lambda pair: (-len(pair[1]), pair[0])):
            example = records[0]
            stem = "devoid" if family == "color" else family
            path = src / f"{stem}_findings.md"
            if family == "complex_rulings":
                path = src.parent / family / "README.md"
            link = f"[Notes]({os.path.relpath(path, out)})" if path.exists() else "Pending"
            name = example["card"].replace("|", "\\|")
            line(f"| {family} | {len(records)} | {name} | {example['id']} | {link} |")
        line()
        line("The [ledger](ledger.jsonl) retains every ruling. See [unresolved rows](remaining.tsv) "
             "for missing tests and [shared checks](shared_only.jsonl) for representative scenarios.")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("runs", nargs="+", type=Path, help="Run directories, oldest first")
    p.add_argument("--snapshot", type=Path, default=OUT / "wotc-rulings-20261227.jsonl")
    p.add_argument("--out", type=Path, default=OUT / "rulings-report")
    args = p.parse_args()
    rows = list(collect(args.snapshot, args.runs))
    args.out.mkdir(parents=True, exist_ok=True)
    write_rows(args.out / "ledger.jsonl", rows)
    write_rows(args.out / "cards.jsonl", card_index(rows))
    write_rows(args.out / "non_gameplay.jsonl", (r for r in rows if r["status"] == "non_gameplay"))
    write_rows(args.out / "source_issues.jsonl", (r for r in rows if r["status"] == "source_issue"))
    write_rows(args.out / "failures.jsonl", (r for r in rows if r["status"] == "failed"))
    write_rows(args.out / "unsupported.jsonl", (r for r in rows if r["status"] not in ("source_issue", "non_gameplay") and any(
        c["status"] == "unsupported" for c in r["checks"])))
    write_rows(args.out / "historical.jsonl", (r for r in rows if conflict_only(r)))
    write_rows(args.out / "failure_groups.jsonl", failure_groups(rows))
    write_rows(args.out / "shared_only.jsonl", (
        r for r in rows if r["checks"] and all(c["scope"] == "shared" for c in r["checks"])
    ))
    with (args.out / "remaining.tsv").open("w") as f:
        for r in rows:
            if r["status"] in ("unassigned", "fixture_error", "missing"):
                print(r["id"], r["card"], " ".join(r["comment"].split()), sep="\t", file=f)
    summary = summarize(rows)
    write_overview(args.out, rows, summary)
    write_rows(args.out / "summary.jsonl", [summary])
    print(summary)


if __name__ == "__main__":
    main()
