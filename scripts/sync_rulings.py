#!/usr/bin/env python3
"""Sync Wizards rulings from Scryfall and join them to the local card catalog."""

from __future__ import annotations

import argparse
import json
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

from download_scryfall_cards import (
    ROOT,
    bulk_download_uri,
    download_file,
    download_file_name,
    fetch_json,
)
from stream_scryfall_blocks import iter_cards

BULK_DATA_URL = "https://api.scryfall.com/bulk-data/rulings"
DEFAULT_OUT = ROOT / "output" / "wotc-rulings.jsonl"


def ruling_key(row: dict) -> tuple[str, str, str]:
    # Scryfall has no stable ruling ID. Edited text appears as removal + addition.
    return row["oracle_id"], row["published_at"], row["comment"]


def joined_rows(cards: Path, source: Path):
    names = {}
    reversible = defaultdict(list)
    for card in iter_cards(cards):
        if oracle_id := card.get("oracle_id"):
            names[oracle_id] = card["name"]
        else:
            for face in card.get("card_faces", []):
                if face_id := face.get("oracle_id"):
                    reversible[face_id].append(card["name"])
    counts = Counter(
        ruling_key(row) for row in iter_cards(source) if row["source"] == "wotc"
    )
    if not names or not counts:
        raise ValueError("Expected a nonempty card catalog and Wizards rulings")

    # Keep unmatched IDs for future catalog changes and auditability.
    for key in sorted(counts, key=lambda k: (names.get(k[0], "~"), *k)):
        oracle_id, published_at, comment = key
        yield {
            "card": names.get(oracle_id),
            "oracle_id": oracle_id,
            "source": "wotc",
            "published_at": published_at,
            "comment": comment,
            "reversible_cards": reversible.get(oracle_id, []),
            "source_rows": counts[key],
        }


def sync(cards: Path, source: Path, out: Path, changes: Path | None = None) -> dict:
    paths = [p.resolve() for p in (cards, source, out, changes) if p is not None]
    if len(paths) != len(set(paths)):
        raise ValueError("Inputs and outputs must have distinct paths")
    previous = {ruling_key(r): r for r in iter_cards(out)} if out.exists() else {}
    totals = dict(rows=0, matched=0, added=0, changed=0, removed=0)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        snapshot = Path(tmp) / "snapshot.jsonl"
        delta = Path(tmp) / "changes.jsonl"
        with snapshot.open("w", encoding="utf-8") as index, delta.open(
            "w", encoding="utf-8"
        ) as log:
            def record(status, old, new):
                totals[status] += 1
                if changes:
                    event = {"status": status, "old": old, "new": new}
                    print(json.dumps(event, ensure_ascii=False), file=log)

            for row in joined_rows(cards, source):
                print(json.dumps(row, ensure_ascii=False), file=index)
                totals["rows"] += 1
                totals["matched"] += row["card"] is not None
                old = previous.pop(ruling_key(row), None)
                if old != row:
                    record("added" if old is None else "changed", old, row)
            for old in previous.values():
                record("removed", old, None)
        if changes:
            changes.parent.mkdir(parents=True, exist_ok=True)
            delta.replace(changes)
        snapshot.replace(out)
    return totals


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cards", type=Path, default=ROOT / "cards.json")
    parser.add_argument("--input", type=Path, help="Offline rulings JSON or JSONL, optionally gzipped")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Joined JSONL snapshot")
    parser.add_argument("--changes", type=Path, help="Write old/new differences as JSONL")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        source = args.input
        if source is None:
            metadata = fetch_json(BULK_DATA_URL)
            uri = bulk_download_uri(metadata)
            if metadata.get("type") != "rulings" or not uri:
                parser.error("Missing Scryfall rulings download URI")
            source = Path(tmp) / download_file_name(uri)
            print(f"Downloading {uri}")
            download_file(uri, source)
        totals = sync(args.cards, source, args.out, args.changes)
    print(f"{args.out} {json.dumps(totals)}")


if __name__ == "__main__":
    main()
