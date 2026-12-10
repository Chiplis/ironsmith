"""Attribute candidate-vs-base output changes to deleted literal rewrite sites.

usage: attribute_sites.py <sites.tsv> <changed.json> <out.tsv> [<base-src-root>]
A site is suspect for a changed card when its needle occurs in the candidate's
surface (display text or audit lines) more often than in the base's (deleting
the rewrite left the needle in place) or, given the base source root to read
the replacement literal from, when the replacement occurs less often.
Comparison is case-sensitive so capitalisation rewrites are caught. Writes one row per site with the
attributed cards, and lists changed cards no site explains.
"""
import collections, csv, json, os, re, sys

sites_path, changed_path, out_path = sys.argv[1:4]
src_root = sys.argv[4] if len(sys.argv) > 4 else None
LIT = re.compile(r'r(#*)"(.*?)"\1|"((?:[^"\\]|\\.)*)"', re.S)


def unescape(body):
    return (body.replace("\\\n", "").replace('\\"', '"').replace("\\n", "\n")
            .replace("\\u{2014}", "\u2014").replace("\\\\", "\\"))


def replacement(site):
    """Second literal argument of the call at the site line, if any."""
    if not src_root:
        return None
    lines = open(os.path.join(src_root, site["file"])).read().split("\n")
    text = "\n".join(lines[int(site["line"]) - 1:int(site["line"]) + 6])
    m = re.search(r'\.(?:replace_lit|replacen|replace)\(\s*', text)
    if not m:
        return None
    lits = []
    for lm in LIT.finditer(text, m.end()):
        lits.append(lm.group(2) if lm.group(2) is not None else unescape(lm.group(3)))
        if len(lits) == 2:
            break
    return lits[1] if len(lits) == 2 else None
sites = list(csv.DictReader(open(sites_path), delimiter="\t"))
changed = {card: info for card, info in json.load(open(changed_path)).items()
           if set(info["fields"]) - {"content_hash"}}

surfaces = {}
for card, info in changed.items():
    surfaces[card] = {
        "display": (info["base_text"], info["cand_text"]),
        "audit": ("\n".join(info["base_audit"]), "\n".join(info["cand_audit"])),
    }

by_site = collections.defaultdict(list)
explained = set()
for i, site in enumerate(sites):
    needle = site["needle"].replace("\\n", "\n")
    if not needle.strip():
        continue
    repl = replacement(site)
    for card, surf in surfaces.items():
        for name, (b, c) in surf.items():
            if c.count(needle) > b.count(needle) or (repl and b.count(repl) > c.count(repl)):
                by_site[i].append(card)
                explained.add(card)
                break

with open(out_path, "w", newline="") as f:
    w = csv.writer(f, delimiter="\t")
    w.writerow(["file", "line", "probe_bucket", "probe_cards", "changed_cards", "needle", "cards"])
    for i, site in enumerate(sites):
        cards = sorted(set(by_site.get(i, [])))
        w.writerow([site["file"], site["line"], site["probe_bucket"], site["cards"], len(cards),
                    site["needle"], " | ".join(cards[:20])])

suspect = [i for i in by_site if by_site[i]]
print("changed cards", len(changed), "explained", len(explained), "unexplained", len(set(changed) - explained))
print("suspect sites", len(suspect), "of", len(sites))
for card in sorted(set(changed) - explained)[:40]:
    print("UNEXPLAINED", card)
