"""Second pass after remove_dead.py: delete `if <string test> { ... }` blocks
whose body is now empty or only returns its input unchanged
(`return line.to_string();`, `return Some(line.to_string());`, optionally
after `let x = ...;` bindings). The guard must consist only of string
content tests (contains / contains_lit / starts_with / ends_with with string
literals, `lower`, `line`, negation and && / ||), so no other control flow is
dropped.

Only blocks that do not occur verbatim (whitespace-normalized) in the
pre-removal copy of the file are touched, so existing fast-path guards stay.

usage: remove_dead_guards.py <original-src-root> <file>...
"""
import re
import sys

STR = r'"(?:[^"\\]|\\.)*"'
CALL = rf'(?:\.(?:to_ascii_lowercase|to_lowercase|trim)\(\))*\s*\.\s*(?:contains_lit|contains|starts_with|ends_with)\(\s*{STR}\s*,?\s*\)'
TEST = rf'!?\s*[a-z_]+{CALL}'
COND = rf'{TEST}(?:\s*(?:&&|\|\|)\s*{TEST})*'
BODY = r'(?:\s*let\s+\w+\s*=[^;{}]*;)*\s*(?:return\s+(?:Some\(\s*)?[a-z_]+\.to_string\(\)\)?\s*;)?\s*'
BLOCK = re.compile(rf'\n([ \t]*)(?://[^\n]*\n[ \t]*)*if\s+{COND}\s*\{{{BODY}\}}[ \t]*\n(?![ \t]*else)', re.S)

import os


def squash(s):
    return re.sub(r"\s+", " ", s)


total = 0
orig_root = sys.argv[1]
for path in sys.argv[2:]:
    text = open(path).read()
    original = squash(open(os.path.join(orig_root, path)).read())
    count = 0
    pos = 0
    while True:
        m = BLOCK.search(text, pos)
        if not m:
            break
        if squash(m.group(0).strip()) in original:
            pos = m.end() - 1
            continue
        text = text[:m.start()] + "\n" + text[m.end():]
        count += 1
    if count:
        open(path, "w").write(text)
        print(count, path)
    total += count
print("removed", total)
