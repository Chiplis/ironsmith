"""Map probe sites (file, line, needle) from the probed source to the current one.

usage: map_sites.py <probe.tsv> <probed-root> <current-root> <buckets> <out.tsv>
  buckets: comma-separated probe buckets to keep, e.g. "2-5 cards,6-50 cards,>50 cards"
The output keeps the probe columns, puts the current line in `line`, and sets
`bucket` to "dead" so remove_dead.py deletes every listed site. A site whose
literal call cannot be found unambiguously near its mapped line is reported
and left out.
"""
import csv, difflib, os, re, sys

tsv, probed_root, current_root, buckets, out = sys.argv[1:6]
keep = set(buckets.split(","))
sys.path.insert(0, os.path.dirname(__file__))

CALL = re.compile(r'\.(replace_lit|replacen|replace)\(\s*')


def literal_value(text, i):
    m = re.match(r'r(#*)"', text[i:i + 10])
    if m:
        end = text.index('"' + m.group(1), i + m.end())
        return text[i + m.end():end]
    m = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S).match(text, i)
    body = m.group(1)
    return (body.replace("\\\n", "").replace('\\"', '"').replace("\\n", "\n")
            .replace("\\u{2014}", "—").replace("\\\\", "\\"))


def call_lines(text, needle):
    """1-based lines where a literal call with this needle starts."""
    found = []
    for m in CALL.finditer(text):
        lit = m.end()
        if (text[lit] == '"' or re.match(r'r#*"', text[lit:lit + 10])) and literal_value(text, lit) == needle:
            found.append(text.count("\n", 0, m.start()) + 1)
    return found


cache = {}


def load(path):
    if path not in cache:
        old = open(os.path.join(probed_root, path)).read()
        new = open(os.path.join(current_root, path)).read()
        sm = difflib.SequenceMatcher(None, old.split("\n"), new.split("\n"), autojunk=False)
        cache[path] = (old, new, sm.get_opcodes())
    return cache[path]


rows = list(csv.DictReader(open(tsv), delimiter="\t"))
fields = list(rows[0].keys())
mapped, missing = [], []
for row in rows:
    if row["bucket"] not in keep:
        continue
    needle = row["needle"].replace("\\n", "\n")
    old, new, ops = load(row["file"])
    line = int(row["line"])
    target = None
    for tag, i1, i2, j1, j2 in ops:
        if i1 <= line - 1 < i2:
            target = j1 + (line - 1 - i1) + 1 if tag == "equal" else j1 + 1
            break
    old_lines = call_lines(old, needle)
    new_lines = call_lines(new, needle)
    # rank of this site among same-needle calls in the probed file
    rank = old_lines.index(line) if line in old_lines else None
    pick = None
    if target in new_lines:
        pick = target
    elif rank is not None and len(old_lines) == len(new_lines):
        pick = new_lines[rank]
    if pick is None:
        missing.append((row["file"], line, needle[:60], target, new_lines))
        continue
    out_row = dict(row)
    out_row["probe_bucket"] = row["bucket"]
    out_row["bucket"] = "dead"
    out_row["line"] = str(pick)
    mapped.append(out_row)

with open(out, "w", newline="") as f:
    w = csv.DictWriter(f, fieldnames=fields + ["probe_bucket"], delimiter="\t")
    w.writeheader()
    w.writerows(mapped)
print("mapped", len(mapped), "missing", len(missing))
for m in missing:
    print("MISSING", *m)
