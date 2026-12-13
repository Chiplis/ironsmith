"""Build the optional event crosswalk from an analysis CSV, without any audio."""
import csv
import json
import math
import sys
from pathlib import Path


def event_id(name):
    result = 2166136261
    for byte in name.lower().encode():
        result = ((result * 16777619) & 0xffffffff) ^ byte
    return str(result)


def index_row(row):
    names = {event_id(name): name.lower() for name in row["Matched events"].split(" | ") if name}
    ids = row["Play event IDs"].split(" | ")
    assert names.keys() <= set(ids)
    # Keep only coarse descriptors. Pitch, timbre, rhythm and envelopes come
    # from the instrument definitions and the independent variant seed.
    seconds = float(row["Duration (s)"])
    hz = float(row["Power spectral centroid (Hz)"])
    peak = float(row["Loudest 10ms window start (ms)"])
    length = sum(seconds > d for d in (.25, .55, 1, 2, 4, 9))
    brightness = sum(hz > f for f in (500, 1200, 2400, 4200))
    rise = sum(peak > ms for ms in (40, 180, 500))
    assert all(math.isfinite(x) for x in (seconds, hz, peak))
    return [row["Bank"], int(row["Media ID"]), [names.get(i, i) for i in ids if i],
            length, brightness, rise]


if __name__ == "__main__":
    with open(sys.argv[1], encoding="utf-8-sig") as source:
        rows = [index_row(r) for r in csv.DictReader(source)]
    assert len({(r[0], r[1]) for r in rows}) == len(rows)
    path = Path(__file__).resolve().parents[1] / "src/lib/audio/events.generated.json"
    path.write_text("[\n" + ",\n".join(json.dumps(r, separators=(",", ":")) for r in rows) + "\n]\n")
