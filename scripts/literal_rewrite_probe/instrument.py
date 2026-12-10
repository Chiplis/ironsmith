"""Instrument every literal-needle string rewrite in ironsmith-text.

Rewrites `.replace("..."`, `.replacen("..."` and `.replace_lit("..."` into
`.probe_replace(file!(), line!(), "..."` / `.probe_replacen(...)`, outside
test code, without shifting line numbers. Writes the list of instrumented
sites to sites.json.

usage: instrument.py <ironsmith-text/src dir> <sites.json>
"""
import json
import os
import re
import sys

src, out = sys.argv[1], sys.argv[2]
# This rewrites <src> IN PLACE. Pointed at the main checkout it breaks the
# build (no replace_probe module there), so only worktree copies are allowed.
_main = os.path.realpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
if os.path.realpath(src).startswith(os.path.join(_main, "crates") + os.sep):
    sys.exit(f"instrument.py: refusing to rewrite the main checkout ({src}); copy it to a worktree first")
CALL = re.compile(r'\.(replace_lit|replacen|replace)\((\s*)(r#*)?"')


def literal_at(text, pos):
    """The string literal starting at pos (a `"` or `r`), roughly unescaped."""
    raw = re.match(r'r(#*)"', text[pos:pos + 10])
    if raw:
        hashes = raw.group(1)
        start = pos + raw.end()
        end = text.find('"' + hashes, start)
        return None if end < 0 else text[start:end]
    m = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S).match(text, pos)
    if not m:
        return None
    body = m.group(1)
    if "\\" in body:
        body = (body.replace("\\\n", "").replace('\\"', '"').replace("\\n", "\n")
                .replace("\\u{2014}", "\u2014").replace("\\\\", "\\"))
    return body


def _skip_ws_comments(text, i):
    n = len(text)
    while i < n:
        if text[i].isspace():
            i += 1
        elif text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
        else:
            break
    return i


def _skip_literal(text, i):
    """If a string/char literal or comment starts at i, return its end; else None."""
    m = re.match(r'b?r(#*)"', text[i:i + 12])
    if m:
        end = text.find('"' + m.group(1), i + m.end())
        return len(text) if end < 0 else end + 1 + len(m.group(1))
    if text[i] == '"' or text.startswith('b"', i):
        j = i + (2 if text[i] == 'b' else 1)
        while j < len(text):
            if text[j] == '\\':
                j += 2
                continue
            if text[j] == '"':
                return j + 1
            j += 1
        return len(text)
    if text[i] == "'":
        if text.startswith("\\", i + 1):
            end = text.find("'", i + 2)
            return len(text) if end < 0 else end + 1
        if i + 2 < len(text) and text[i + 2] == "'":
            return i + 3
        return i + 1  # lifetime
    if text.startswith("//", i) or text.startswith("/*", i):
        return _skip_ws_comments(text, i)
    return None


def _match_close(text, i, open_ch, close_ch):
    """i at open_ch; return index after its matching close_ch."""
    depth = 0
    n = len(text)
    while i < n:
        end = _skip_literal(text, i)
        if end is not None and end > i:
            i = end
            continue
        c = text[i]
        if c == open_ch:
            depth += 1
        elif c == close_ch:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


def test_ranges(text):
    """Byte ranges of items gated by #[cfg(test)] (module, fn, use...)."""
    ranges = []
    for m in re.finditer(r"#\[cfg\(test\)\]", text):
        i = m.end()
        while True:
            i = _skip_ws_comments(text, i)
            if text.startswith("#[", i):
                i = _match_close(text, i + 1, "[", "]")
            else:
                break
        # item body: first top-level '{' or ';'
        j = i
        n = len(text)
        while j < n:
            end = _skip_literal(text, j)
            if end is not None and end > j:
                j = end
                continue
            if text[j] == ";":
                j += 1
                break
            if text[j] == "{":
                j = _match_close(text, j, "{", "}")
                break
            j += 1
        ranges.append((m.start(), j))
    return ranges


sites = []
for root, dirs, files in os.walk(src):
    if os.sep + "tests" in root + os.sep and root.rstrip(os.sep).split(os.sep)[-1] == "tests":
        continue
    if "/tests/" in root + "/":
        continue
    for name in files:
        if not name.endswith(".rs") or name.endswith("tests.rs") or name == "replace_probe.rs":
            continue
        path = os.path.join(root, name)
        text = open(path).read()
        excluded = test_ranges(text)
        pieces, last, count = [], 0, 0
        for m in CALL.finditer(text):
            if any(a <= m.start() < b for a, b in excluded):
                continue
            kind = m.group(1)
            lit_pos = m.end() - 1 - len(m.group(3) or "")
            needle = literal_at(text, lit_pos)
            if needle is None or len(needle) == 0:
                continue
            line = text.count("\n", 0, m.start()) + 1
            method = "probe_replacen" if kind == "replacen" else "probe_replace"
            pieces.append(text[last:m.start()])
            pieces.append(f".{method}(file!(), line!(),{m.group(2)}")
            last = m.end() - 1 - len(m.group(3) or "")
            rel = os.path.relpath(path, src)
            sites.append({"file": "crates/ironsmith-text/src/" + rel, "line": line, "kind": kind, "needle": needle})
            count += 1
        if count:
            pieces.append(text[last:])
            body = "".join(pieces)
            # Appended after the last line so line!() keeps the original numbers.
            body = body.rstrip("\n") + "\n#[allow(unused_imports)]\nuse crate::replace_probe::ProbeReplace as _;\n"
            open(path, "w").write(body)

json.dump(sites, open(out, "w"), indent=0)
print(len(sites), "sites in", len({s["file"] for s in sites}), "files")
