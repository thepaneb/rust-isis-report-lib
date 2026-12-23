#!/usr/bin/env python3
"""Lock the public API surface of the crate.

Scans the source for public items (``pub`` declarations) and compares them with
the checked-in snapshot. Adding, removing or renaming a public item fails
``--check`` until the snapshot is regenerated on purpose:

    python parity/public_api.py            # rewrite the snapshot
    python parity/public_api.py --check    # fail when the surface changed

The crate follows the 1.x contract (see docs/stability.md): the snapshot keeps
the surface intentional, it does not remove anything by itself.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The workspace splits the surface over several crates; the first keeps the
# historical unprefixed module names.
SOURCES = [
    (ROOT / "crates" / "isis-report-lib" / "src", ""),
    (ROOT / "crates" / "isis-report-pdf" / "src", "pdf::"),
    (ROOT / "crates" / "isis-report-core" / "src", "core::"),
]
SNAPSHOT = ROOT / "parity" / "public-api.txt"

# pub fn/struct/enum/... but not pub(crate)/pub(super); captures the kind and name.
ITEM = re.compile(r"^\s*pub\s+(fn|struct|enum|trait|type|const|static|mod)\s+([A-Za-z_][A-Za-z0-9_]*)")
# Re-exports: `pub use path::to::{...}` is recorded as one line per path.
USE = re.compile(r"^\s*pub\s+use\s+([^;]+);")


def module_name(path: Path, source: Path, prefix: str) -> str:
    relative = path.relative_to(source).as_posix()
    module = relative[:-3].replace("/", "::") if relative.endswith(".rs") else relative
    return prefix + module


def source_lines():
    for source, prefix in SOURCES:
        for path in sorted(source.rglob("*.rs")):
            module = module_name(path, source, prefix)
            for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
                yield module, number, line


def surface() -> list[str]:
    items = set()
    for module, _, line in source_lines():
        item = ITEM.match(line)
        if item:
            items.add(f"{module}: {item.group(1)} {item.group(2)}")
        export = USE.match(line)
        if export:
            target = " ".join(export.group(1).split())
            items.add(f"{module}: use {target}")
    return sorted(items)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when the snapshot is stale")
    args = parser.parse_args()

    current = surface()
    if args.check:
        if not SNAPSHOT.exists():
            print(f"{SNAPSHOT.relative_to(ROOT)} is missing; run: python parity/public_api.py", file=sys.stderr)
            return 1
        expected = SNAPSHOT.read_text(encoding="utf-8").splitlines()
        if current != expected:
            added = sorted(set(current) - set(expected))
            removed = sorted(set(expected) - set(current))
            for line in added:
                print(f"+ {line}", file=sys.stderr)
            for line in removed:
                print(f"- {line}", file=sys.stderr)
            print(
                "the public API surface changed; if intentional run: python parity/public_api.py",
                file=sys.stderr,
            )
            return 1
        print(f"public API surface is current ({len(current)} items)")
        return 0

    SNAPSHOT.write_text("\n".join(current) + "\n", encoding="utf-8")
    print(f"wrote {SNAPSHOT.relative_to(ROOT)} ({len(current)} items)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
