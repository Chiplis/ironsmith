"""Instrument every literal-needle string inspection in ironsmith-text.

Rewrites `.contains("...")`, `.starts_with("...")`, `.strip_prefix("...")` and
the other calls in METHODS into `.probe_<method>(file!(), line!(), "...")`,
outside test code, without shifting line numbers. Writes the instrumented
sites to a JSON file.

usage: instrument_inspect.py <ironsmith-text/src copy> <sites.json> [--skip file:line ...]
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

src, out = sys.argv[1], sys.argv[2]
skips = set()
if "--skip" in sys.argv:
    skips = set(sys.argv[sys.argv.index("--skip") + 1:])
# This rewrites <src> IN PLACE; never the main checkout.
_main = os.path.realpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
if os.path.realpath(src).startswith(os.path.join(_main, "crates") + os.sep):
    sys.exit(f"instrument_inspect.py: refusing to rewrite the main checkout ({src})")

METHODS = [
    "starts_with", "ends_with", "contains", "strip_prefix", "strip_suffix",
    "split_once", "rsplit_once", "find", "rfind", "eq_ignore_ascii_case",
    "trim_start_matches", "trim_end_matches", "split", "matches",
]
CALL = re.compile(r"\.(" + "|".join(METHODS) + r')\((\s*)"((?:[^"\\]|\\.)*)"(\s*,?\s*)\)', re.S)
# Files pulled in with include!: the trait import must sit in the includer.
INCLUDED = re.compile(r'include!\("([^"]+)"\)')


def unescape(body):
    if "\\" not in body:
        return body
    return (body.replace("\\\n", "").replace('\\"', '"').replace("\\n", "\n")
            .replace("\\u{2014}", "—").replace("\\u{1}", "\u0001")
            .replace("\\'", "'").replace("\\\\", "\\"))


def load_instrument_helpers():
    # Reuse the brace/literal scanner from instrument.py without running it.
    text = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "instrument.py")).read()
    start = text.index("def _skip_ws_comments")
    end = text.index("sites = []")
    scope = {"re": re}
    exec(text[start:end], scope)
    return scope["test_ranges"], scope["_skip_literal"]


test_ranges, _skip_literal = load_instrument_helpers()


def code_mask(text):
    """True for bytes that are code (not inside a string/char literal or comment)."""
    mask = bytearray(b"\x01") * len(text)
    i, n = 0, len(text)
    while i < n:
        end = _skip_literal(text, i)
        if end is not None and end > i:
            # keep the opening quote of a string as code so CALL can anchor on it
            for k in range(i, min(end, n)):
                mask[k] = 0
            i = end
        else:
            i += 1
    return mask


included = set()
paths = []
for root, dirs, files in os.walk(src):
    if "/tests/" in root + "/":
        continue
    for name in files:
        if not name.endswith(".rs") or name.endswith("tests.rs") or name in ("replace_probe.rs", "inspect_probe.rs"):
            continue
        path = os.path.join(root, name)
        paths.append(path)
        for m in INCLUDED.finditer(open(path).read()):
            included.add(os.path.normpath(os.path.join(root, m.group(1))))

TAIL = "\n#[allow(unused_imports)]\nuse crate::inspect_probe::ProbeInspect as _;\n"
sites = []
need_tail = set()
bodies = {}
for path in paths:
    text = open(path).read()
    excluded = test_ranges(text)
    mask = code_mask(text)
    rel = "crates/ironsmith-text/src/" + os.path.relpath(path, src)
    pieces, last, count = [], 0, 0
    for m in CALL.finditer(text):
        if any(a <= m.start() < b for a, b in excluded):
            continue
        if not mask[m.start()]:
            continue  # the call text itself sits inside a literal or comment
        needle = unescape(m.group(3))
        if not needle:
            continue
        line = text.count("\n", 0, m.start()) + 1
        if f"{rel}:{line}" in skips:
            continue
        method = m.group(1)
        pieces.append(text[last:m.start()])
        pieces.append(f".probe_{method}(file!(), line!(),{m.group(2)}\"{m.group(3)}\"{m.group(4)})")
        last = m.end()
        sites.append({"file": rel, "line": line, "method": method, "needle": needle})
        count += 1
    if count:
        pieces.append(text[last:])
        bodies[path] = "".join(pieces)
        need_tail.add(path)

# A file that is include!d gets its import from the file that includes it.
for path in list(need_tail):
    if os.path.normpath(path) in included:
        need_tail.discard(path)
        for other in paths:
            text = bodies.get(other) or open(other).read()
            if any(os.path.normpath(os.path.join(os.path.dirname(other), m.group(1))) == os.path.normpath(path)
                   for m in INCLUDED.finditer(text)):
                bodies.setdefault(other, text)
                need_tail.add(other)

for path, body in bodies.items():
    if path in need_tail:
        body = body.rstrip("\n") + TAIL
    open(path, "w").write(body)

json.dump(sites, open(out, "w"), indent=0)
print(len(sites), "inspection sites in", len({s["file"] for s in sites}), "files")
