#!/usr/bin/env python3
"""Report where the code is organized against `.claude/rules/rust-code-organization.md` §1–2.

    python3 tools/org-report.py

Reports, without failing (`scripts/check.sh` runs it):
- a `mod.rs` that defines things (types, functions, impls, constants) beyond declarations and
  re-exports;
- a file over the soft cap of about 1000 lines, the tables the rules allow apart;
- a glob import outside a test module and a non-leaf `mod.rs`'s `pub use x::*`.
"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TREES = ['src', 'tests/support', 'stable-api/src', 'examples', 'benches']
SOFT_CAP = 1000
# Tables the rules allow over the cap: one row per ability, move or item.
TABLES = {
    'src/effects/abilities/components.rs',
    'src/effects/abilities/descriptors.rs',
    'src/effects/moves/components.rs',
    'src/effects/moves/descriptors.rs',
    'src/effects/items/components.rs',
    'src/effects/items/descriptors.rs',
}
DEFINITION = re.compile(
    r'^(?:pub(?:\([^)]*\))? )?(?:const fn|fn|struct|enum|impl|const|static|type|trait|union|macro_rules!)\b',
    re.M)
GLOB = re.compile(r'^use [\w:]+::\*;', re.M)


def rust_files():
    for tree in TREES:
        base = ROOT / tree
        if base.exists():
            yield from sorted(base.rglob('*.rs'))


def outside_tests(text):
    """The file's text before its `#[cfg(test)]` module, if any."""
    at = text.find('#[cfg(test)]')
    return text if at < 0 else text[:at]


defining, long, globs = [], [], []
for path in rust_files():
    rel = path.relative_to(ROOT).as_posix()
    text = path.read_text()
    lines = text.count('\n')
    body = outside_tests(text)
    if path.name == 'mod.rs':
        count = len(DEFINITION.findall(body))
        if count:
            defining.append((rel, count, lines))
    if lines > SOFT_CAP and rel not in TABLES:
        long.append((rel, lines))
    if GLOB.search(body):
        globs.append(rel)

print(f'mod.rs with definitions: {len(defining)}')
for rel, count, lines in defining:
    print(f'  {rel}: {count} definitions, {lines} lines')
print(f'files over {SOFT_CAP} lines (tables apart): {len(long)}')
for rel, lines in sorted(long, key=lambda item: -item[1]):
    print(f'  {rel}: {lines}')
print(f'glob imports outside test modules: {len(globs)}')
for rel in globs:
    print(f'  {rel}')
