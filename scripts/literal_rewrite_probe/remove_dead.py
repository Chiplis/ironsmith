"""Delete literal rewrites the corpus probe found dead.

usage: remove_dead.py <rewrites.tsv> [--dry-run]

Per dead site (file, line, needle):
  * a statement `x = x.replace(..);` / `let x = x.replace(..);` whose whole
    right side is that call is deleted, with the comment lines directly above
    it;
  * a call that is one link of a longer chain is cut from the chain, with
    comment lines directly above it when it starts its own line;
  * a call that is the only transformation of a value used elsewhere
    (`return line.replace(..)`, `format!(.., x.replace(..))`) becomes
    `.to_string()`, which is what the dead call returned for every card;
  * afterwards, an `if <guard> { }` left empty whose guard only tests string
    contents is deleted.
Sites are processed bottom-up per file so earlier offsets stay valid.
"""
import collections
import csv
import re
import sys

tsv = sys.argv[1]
dry = "--dry-run" in sys.argv


def skip_string(text, i):
    """i at a string/char/comment start; return index after it, else None."""
    if text.startswith("//", i):
        j = text.find("\n", i)
        return len(text) if j < 0 else j
    if text.startswith("/*", i):
        return text.index("*/", i) + 2
    m = re.match(r'b?r(#*)"', text[i:i + 12])
    if m:
        end = text.index('"' + m.group(1), i + m.end())
        return end + 1 + len(m.group(1))
    if text[i] == '"' or text.startswith('b"', i):
        j = i + (2 if text[i] == "b" else 1)
        while text[j] != '"':
            j += 2 if text[j] == "\\" else 1
        return j + 1
    if text[i] == "'":
        m = re.match(r"'(\\.[^']*|[^'\\])'", text[i:i + 12])
        if m:
            return i + m.end()
    return None


def matching(text, open_idx):
    """Index of the bracket closing the one at open_idx."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    stack = [pairs[text[open_idx]]]
    i = open_idx + 1
    while stack:
        nxt = skip_string(text, i) if text[i] in "\"'/br" else None
        if nxt is not None and nxt > i:
            i = nxt
            continue
        c = text[i]
        if c in pairs:
            stack.append(pairs[c])
        elif c in ")]}":
            assert c == stack.pop(), (open_idx, i)
        i += 1
    return i - 1


def literal_value(text, i):
    m = re.match(r'r(#*)"', text[i:i + 10])
    if m:
        end = text.index('"' + m.group(1), i + m.end())
        return text[i + m.end():end]
    m = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S).match(text, i)
    body = m.group(1)
    return (body.replace("\\\n", "").replace('\\"', '"').replace("\\n", "\n")
            .replace("\\u{2014}", "—").replace("\\\\", "\\"))


CALL = re.compile(r'\.(replace_lit|replacen|replace)\(\s*')


def locate(text, line_starts, line, needle):
    start = line_starts[line - 1]
    end = line_starts[line] if line < len(line_starts) else len(text)
    for m in CALL.finditer(text, start):
        if m.start() >= end:
            break
        lit = m.end()
        if (text[lit] == '"' or re.match(r'r#*"', text[lit:lit + 10])) and literal_value(text, lit) == needle:
            return m.start(), text.index("(", m.start())
    return None


def line_start(text, i):
    return text.rfind("\n", 0, i) + 1


def strip_comment_block_above(text, start):
    """Extend start upward over // comment lines directly above it."""
    while True:
        prev_end = start - 1
        if prev_end <= 0:
            return start
        prev_start = line_start(text, prev_end)
        if text[prev_start:prev_end].strip().startswith("//"):
            start = prev_start
        else:
            return start


def statement_bounds(text, seg_start, seg_end):
    """Bounds of the statement containing the segment, if it ends with `;`."""
    i = seg_start
    depth = 0
    # walk back to the statement start: previous ; { } at depth 0
    j = seg_start - 1
    while j >= 0:
        c = text[j]
        if c in ")]":
            depth += 1
        elif c in "([":
            if depth == 0:
                return None
            depth -= 1
        elif c in ";{}" and depth == 0:
            break
        j -= 1
    stmt_start = j + 1
    k = seg_end + 1
    while k < len(text) and text[k] in " \t\n":
        k += 1
    if k >= len(text) or text[k] != ";":
        return stmt_start, None
    return stmt_start, k


edits = collections.defaultdict(list)
for row in csv.DictReader(open(tsv), delimiter="\t", quoting=csv.QUOTE_NONE):
    if row["bucket"] == "dead":  # map_sites.py marks any selected site "dead"
        edits[row["file"]].append((int(row["line"]), row["needle"].replace("\\n", "\n")))

stats = collections.Counter()
for path, sites in edits.items():
    text = open(path).read()
    cut = text.find("#[cfg(test)]")
    for line, needle in sorted(sites, reverse=True):
        line_starts = [0] + [m.end() for m in re.finditer("\n", text)]
        found = locate(text, line_starts, line, needle)
        if not found:
            stats["not-found"] += 1
            print("NOT FOUND", path, line, needle[:60])
            continue
        seg_start, open_paren = found
        seg_end = matching(text, open_paren)
        bounds = statement_bounds(text, seg_start, seg_end)
        stmt_start, semi = bounds if bounds else (seg_start, None)
        stmt = text[stmt_start:seg_start].strip() if bounds else ""
        after = text[seg_end + 1:]
        chained_after = re.match(r"\s*(//[^\n]*\n\s*)*\.", after) is not None
        receiver_m = re.fullmatch(r"(?:let\s+(?:mut\s+)?)?(\w+)\s*=\s*(\w+)", stmt, re.S)
        if semi is not None and receiver_m and receiver_m.group(1) == receiver_m.group(2) and not chained_after:
            first = stmt_start + len(text[stmt_start:]) - len(text[stmt_start:].lstrip())
            tail = text[semi + 1:text.index("\n", semi)]
            if text[line_start(text, first):first].strip() == "" and tail.strip() == "":
                start = strip_comment_block_above(text, line_start(text, first))
                end = text.index("\n", semi) + 1
            else:
                start, end = first, semi + 1
            text = text[:start] + text[end:]
            stats["statement"] += 1
            continue
        before = text[:seg_start]
        prev_is_chain = re.search(r"\)\s*(//[^\n]*\n\s*)*$", before) is not None
        own_line = text[line_start(text, seg_start):seg_start].strip() == ""
        if chained_after or prev_is_chain:
            if own_line:
                start = strip_comment_block_above(text, line_start(text, seg_start))
                end = seg_end + 1
                # keep a trailing `;` / `)` on the cut line attached to the chain
                rest_of_line = text[end:text.index("\n", end)]
                if rest_of_line.strip() == "":
                    end = text.index("\n", end) + 1
                    text = text[:start] + text[end:]
                else:
                    # e.g. `.replace(..);` ends the chain: move `;` up
                    prev_line_end = start - 1
                    text = text[:prev_line_end] + rest_of_line.strip() + text[text.index("\n", end):]
            else:
                text = text[:seg_start] + text[seg_end + 1:]
            stats["chain-link"] += 1
            continue
        text = text[:seg_start] + ".to_string()" + text[seg_end + 1:]
        stats["to_string"] += 1
    # empty guards left behind
    guard = re.compile(r'\n([ \t]*)if (?:[\w.!&|() ]|"(?:[^"\\]|\\.)*")+? \{\s*\}\n(?!\s*else)')
    while True:
        m = guard.search(text)
        if not m:
            break
        text = text[:m.start()] + "\n" + text[m.end():]
        stats["empty-guard"] += 1
    if not dry:
        open(path, "w").write(text)

print(dict(stats))
