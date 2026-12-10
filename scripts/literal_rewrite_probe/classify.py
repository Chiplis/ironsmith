"""Join instrumented sites with probe hits and classify each rewrite.

usage: classify.py sites.json hits.tsv out_dir
"""
import collections
import csv
import json
import os
import sys

sites = json.load(open(sys.argv[1]))
hits = {}
with open(sys.argv[2]) as f:
    for row in csv.DictReader(f, delimiter="\t"):
        hits[(row["file"], int(row["line"]))] = row
out = sys.argv[3]
os.makedirs(out, exist_ok=True)

# Several literals may share one call line (rare); a hit is per call line.
by_line = collections.defaultdict(list)
for site in sites:
    by_line[(site["file"], site["line"])].append(site)


def bucket(row):
    if row is None:
        return "dead"
    cards = int(row["cards"])
    overflow = row["cards_overflow"] == "true"
    if cards == 0:
        return "fires-no-card"
    if cards == 1:
        return "1 card"
    if cards <= 5:
        return "2-5 cards"
    if cards <= 50 and not overflow:
        return "6-50 cards"
    return ">50 cards"


rows = []
for key, group in by_line.items():
    row = hits.get(key)
    for site in group:
        surfaces = []
        if row:
            for name, col in (("display", "display_cards"), ("audit", "audit_cards"), ("other", "other_cards")):
                if int(row[col]) > 0:
                    surfaces.append(name)
        rows.append({
            **site,
            "bucket": bucket(row),
            "long": len(site["needle"]) >= 40,
            "cards": int(row["cards"]) if row else 0,
            "overflow": bool(row and row["cards_overflow"] == "true"),
            "surfaces": "+".join(surfaces),
            "sample": row["sample"] if row else "",
        })

ORDER = ["dead", "fires-no-card", "1 card", "2-5 cards", "6-50 cards", ">50 cards"]
summary = collections.Counter(r["bucket"] for r in rows)
summary_long = collections.Counter(r["bucket"] for r in rows if r["long"])
per_file = collections.defaultdict(collections.Counter)
for r in rows:
    per_file[r["file"]][r["bucket"]] += 1
surface_counts = collections.Counter(r["surfaces"] for r in rows if r["bucket"] != "dead")

with open(os.path.join(out, "rewrites.tsv"), "w") as f:
    w = csv.writer(f, delimiter="\t")
    w.writerow(["bucket", "file", "line", "kind", "cards", "surfaces", "needle", "sample_cards"])
    for r in sorted(rows, key=lambda r: (ORDER.index(r["bucket"]), r["file"], r["line"])):
        w.writerow([r["bucket"], r["file"], r["line"], r["kind"],
                    f'{r["cards"]}{"+" if r["overflow"] else ""}', r["surfaces"],
                    r["needle"].replace("\n", "\\n"), r["sample"]])

print("total", len(rows))
for b in ORDER:
    print(f"{b:14} {summary[b]:5}   long(>=40) {summary_long[b]:5}")
print("surfaces of live rewrites:", dict(surface_counts))
print()
print("per file (top 12 by count):")
for file, counter in sorted(per_file.items(), key=lambda kv: -sum(kv[1].values()))[:12]:
    print(f"  {sum(counter.values()):4}  " + "  ".join(f"{b}:{counter[b]}" for b in ORDER if counter[b]) + f"   {file}")
json.dump({"summary": summary, "summary_long": summary_long,
           "per_file": {k: dict(v) for k, v in per_file.items()},
           "surfaces": surface_counts}, open(os.path.join(out, "summary.json"), "w"), indent=1)
