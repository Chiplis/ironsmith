"""Instrument a crate's text producers for provenance (probe worktree only).

  format!(...)            -> pfmt!(...)    records the formatted string
  "lit".to_string()       -> plit!("lit")  records the literal
  "lit".to_owned()        -> plit!("lit")

and defines both macros at the top of the crate's lib.rs, before any module,
so textual macro scoping reaches every submodule. Line numbers are preserved
(the macro definitions go on the same line as the first item), so
file!()/line!() in a record point at the real source line.

usage: instrument_provenance.py <crate src dir> <core|external>
`core` records through crate::provenance, `external` through
::ironsmith_core::provenance.
"""
import os
import re
import sys

src, mode = sys.argv[1], sys.argv[2]
# Files or directories other crates include via #[path]: they compile in a
# crate without the macros, so leave them alone.
skip = [os.path.realpath(p) for p in sys.argv[3:]]
path = "crate::provenance" if mode == "core" else "::ironsmith_core::provenance"

MACROS = (
    "#[allow(unused_macros)] macro_rules! pfmt { ($($t:tt)*) => {{ let __s = ::std::format!($($t)*); "
    f"{path}::record('f', file!(), line!(), &__s); __s }}}} }} "
    "#[allow(unused_macros)] macro_rules! plit { ($l:literal) => {{ let __s: ::std::string::String = ::std::string::ToString::to_string($l); "
    f"{path}::record('l', file!(), line!(), &__s); __s }}}} }} "
)

FORMAT = re.compile(r'(?<![\w:!])format!\(')
# A plain (non-raw) string literal on one line, preceded by a delimiter so we
# don't start inside a char literal or another string, then .to_string().
LITERAL = re.compile(r'(?<=[\s(\[{,=>:])"((?:[^"\\\n]|\\.)*)"\.(?:to_string|to_owned)\(\)')

changed = 0
for root, _, files in os.walk(src):
    for name in files:
        if not name.endswith(".rs"):
            continue
        file = os.path.join(root, name)
        real = os.path.realpath(file)
        if any(real == p or real.startswith(p + os.sep) for p in skip):
            continue
        text = open(file).read()
        if "macro_export" in text:
            continue  # exported macros expand in other crates without pfmt!
        new = FORMAT.sub("pfmt!(", text)
        new = LITERAL.sub(lambda m: f'plit!("{m.group(1)}")', new)
        if new != text:
            open(file, "w").write(new)
            changed += 1

lib = os.path.join(src, "lib.rs")
lines = open(lib).read().split("\n")
# Skip the leading inner attributes, inner docs, comments and blank lines;
# an inner attribute may span lines until its brackets balance.
i, depth = 0, 0
while i < len(lines):
    stripped = lines[i].strip()
    if depth > 0:
        depth += stripped.count("[") - stripped.count("]")
        i += 1
        continue
    if stripped.startswith("#!["):
        depth = stripped.count("[") - stripped.count("]")
        i += 1
        continue
    if stripped == "" or stripped.startswith("//"):
        i += 1
        continue
    break
lines[i] = MACROS + lines[i]
open(lib, "w").write("\n".join(lines))
print(f"{src}: {changed} files instrumented; macros at lib.rs line {i + 1}")
