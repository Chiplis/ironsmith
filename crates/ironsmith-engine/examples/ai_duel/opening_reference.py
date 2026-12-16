"""Descriptive benchmark only. These aggregates are never policy inputs."""

from collections import defaultdict
from pathlib import Path
import json, sys

# Snapshot of MyMTGO's recorded hand-size tables viewed 2026-12-14.
# The links are live and can show different rolling windows on later visits.
REFERENCES = [
    ("pauper", "Red Madness", 2561, 3399, "red-madness"),
    (
        "pauper",
        "Ruby Storm",
        904,
        1314,
        "ruby-storm?event=12858965&version=bee6644d-de44-4201-8418-dc8d50d91b47",
    ),
    (
        "pauper",
        "Dimir Faeries",
        677,
        924,
        "dimir-faeries?event=12860543&version=0426cbcc-873f-4622-a464-6d24ae5e788e",
    ),
    ("pauper", "Dimir Control", 1537, 2007, "dimir-control"),
    ("pauper", "Grixis Affinity", 442, 639, "grixis-affinity"),
    (
        "pauper",
        "Tron",
        534,
        868,
        "tron?event=12859868&version=6522cc5b-d500-4d7d-9c10-333c3b5b7d6e",
    ),
    ("vintage", "Doomsday", 160, 203, "doomsday"),
]


def reference(records):
    seen = set()
    grouped = defaultdict(list)
    for row in records:
        if (
            row["id"] in seen
            or not 0 <= row["kept"] <= row["samples"]
            or row["samples"] <= 0
        ):
            raise ValueError("duplicate list or invalid sample")
        seen.add(row["id"])
        grouped[row["format"], row["name"]].append(row)
    results = []
    for fmt, name, kept, n, slug in REFERENCES:
        group = grouped[fmt, name]
        if not group:
            continue
        total = sum(r["samples"] for r in group)
        k = sum(r["kept"] for r in group)
        results.append(
            dict(
                format=fmt,
                name=name,
                lists=[r["id"] for r in group],
                kept=k,
                samples=total,
                rate=k / total,
                reference_kept=kept,
                reference_games=n,
                reference_rate=kept / n,
                gap=k / total - kept / n,
                source=f"https://mymtgo.com/metagame/{fmt}/{slug}",
            )
        )
    return results


if __name__ == "__main__":
    rows = []
    for path in sys.argv[1:]:
        with Path(path).open() as f:
            rows.extend(map(json.loads, f))
    if not rows:
        raise SystemExit("Pass at least one nonempty openings log")
    print(json.dumps(reference(rows), indent=2))
