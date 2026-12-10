"""Cards a literal rewrite site fired on, from ablate_sites --fired-out.

usage: site_cards.py <fired_all.json> <out.txt> <file-suffix>:<line>[:<needle>] ...
Writes the union of the sites' card sets, one name per line, and prints
per-site counts. A site is matched by path suffix and line (and needle when
given, for lines with several calls).
"""
import json, sys

fired = json.load(open(sys.argv[1]))
out = sys.argv[2]
cards = set()
for spec in sys.argv[3:]:
    parts = spec.split(":", 2)
    suffix, line = parts[0], int(parts[1])
    needle = parts[2] if len(parts) > 2 else None
    hits = [s for s in fired if s["file"].endswith(suffix) and s["line"] == line
            and (needle is None or s["needle"] == needle)]
    n = set().union(*(set(s["cards"]) for s in hits)) if hits else set()
    print(f"{spec}: {len(hits)} call(s), {len(n)} cards")
    cards |= n
open(out, "w").write("".join(c + "\n" for c in sorted(cards)))
print("total", len(cards), "->", out)
