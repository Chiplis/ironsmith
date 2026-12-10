"""Compare two dump_text_surfaces JSONL files face by face.

usage: compare_dumps.py [--subset] <base.jsonl> <cand.jsonl> <diffs.txt> [<changed.json>]
--subset compares only the cards present in the candidate.
Prints card counts per changed field (coverage, compiled text, audit,
scores). Writes a readable diff per changed card, and optionally a JSON
{card: {"fields": [...], "base_text": ..., "cand_text": ..., "base_audit": [...], "cand_audit": [...]}}.
"""
import collections, difflib, json, sys

argv = sys.argv[1:]
subset = "--subset" in argv
argv = [a for a in argv if a != "--subset"]
base_path, cand_path, out_path = argv[:3]
json_out = argv[3] if len(argv) > 3 else None


def load(path):
    rows = {}
    for line in open(path):
        r = json.loads(line)
        rows[(r["registry_card"], r["face"])] = r
    return rows


base, cand = load(base_path), load(cand_path)
if subset:
    names = {k[0] for k in cand}
    base = {k: v for k, v in base.items() if k[0] in names}
COVERAGE = ["parse_status", "parse_error", "oracle_coverage", "compiled_coverage",
            "has_unimplemented", "semantic_mismatch", "parse_lossy", "parse_loss_reasons",
            "parse_loss_count", "line_delta", "presentation_dependent_lines",
            "display_masks_semantics"]
SCORES = ["similarity_score", "display_similarity_score", "semantic_similarity_score"]
TEXT = ["compiled_text", "audit"]  # content_hash changes every run

cards_base = {k[0] for k in base}
cards_cand = {k[0] for k in cand}
print(f"cards base {len(cards_base)} cand {len(cards_cand)}; faces base {len(base)} cand {len(cand)}")
print("faces only in base", len(set(base) - set(cand)), "only in cand", len(set(cand) - set(base)))

changed = collections.defaultdict(set)   # field -> cards
drops = collections.defaultdict(set)
rises = collections.defaultdict(set)
per_card = collections.defaultdict(lambda: {"fields": set(), "faces": []})
for key in sorted(set(base) & set(cand)):
    b, c = base[key], cand[key]
    fields = []
    for f in COVERAGE + TEXT + SCORES:
        if b.get(f) != c.get(f):
            fields.append(f)
            changed[f].add(key[0])
    for f in SCORES:
        bv, cv = b.get(f) or 0.0, c.get(f) or 0.0
        if cv < bv - 1e-9:
            drops[f].add(key[0])
        elif cv > bv + 1e-9:
            rises[f].add(key[0])
    if fields:
        per_card[key[0]]["fields"].update(fields)
        per_card[key[0]]["faces"].append(key)

print("cards with any change", len(per_card))
for f in COVERAGE + TEXT + SCORES:
    if changed[f]:
        print(f"  {f}: {len(changed[f])} cards")
coverage_cards = set().union(*(changed[f] for f in COVERAGE)) if any(changed[f] for f in COVERAGE) else set()
print("coverage changed (any coverage field)", len(coverage_cards))
for f in SCORES:
    print(f"  {f}: drops {len(drops[f])} rises {len(rises[f])}")

with open(out_path, "w") as out:
    for card in sorted(per_card):
        info = per_card[card]
        out.write(f"=== {card}  [{', '.join(sorted(info['fields']))}]\n")
        for key in info["faces"]:
            b, c = base[key], cand[key]
            for f in SCORES:
                if b.get(f) != c.get(f):
                    out.write(f"  {f}: {b.get(f)} -> {c.get(f)}\n")
            for f in COVERAGE:
                if b.get(f) != c.get(f):
                    out.write(f"  {f}: {b.get(f)!r} -> {c.get(f)!r}\n")
            for f, split in (("compiled_text", lambda v: (v or "").split("\n")), ("audit", lambda v: v or [])):
                if b.get(f) != c.get(f):
                    out.write(f"  --- {f}\n")
                    for d in difflib.unified_diff(split(b.get(f)), split(c.get(f)), lineterm="", n=0):
                        if not d.startswith(("---", "+++", "@@")):
                            out.write(f"    {d}\n")
if json_out:
    data = {}
    for card, info in per_card.items():
        key = info["faces"][0]
        data[card] = {
            "fields": sorted(info["fields"]),
            "base_text": "\n".join((base[k].get("compiled_text") or "") for k in info["faces"]),
            "cand_text": "\n".join((cand[k].get("compiled_text") or "") for k in info["faces"]),
            "base_audit": [l for k in info["faces"] for l in (base[k].get("audit") or [])],
            "cand_audit": [l for k in info["faces"] for l in (cand[k].get("audit") or [])],
        }
    json.dump(data, open(json_out, "w"), indent=1)
