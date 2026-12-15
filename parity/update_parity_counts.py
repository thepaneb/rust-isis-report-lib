#!/usr/bin/env python3
"""Refresh the test counts in ``docs/parity.md`` and ``docs/roadmap.md`` from the real suites.

The Rust count comes from ``cargo test --workspace --all-features -- --list``
(test entries, including doctests). The Python count needs a checkout of the
reference repository; without ``--python-repo`` the existing numbers are kept.

Usage:
    python parity/update_parity_counts.py
    python parity/update_parity_counts.py --check
    python parity/update_parity_counts.py --python-repo ../isis-report-lib
"""

from __future__ import annotations

import argparse
import difflib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PARITY_DOC = ROOT / "docs" / "parity.md"
ROADMAP_DOC = ROOT / "docs" / "roadmap.md"

# Test entries listed by libtest end with ": test"; doctests look like
# "crates/.../src/lib.rs - inputs::from_json_str (line 299): test".
TEST_ENTRY = re.compile(r": test$", re.MULTILINE)
DOCTEST_ENTRY = re.compile(r"\.rs - .*\(line \d+\): test$", re.MULTILINE)

PARITY_RUST = re.compile(
    r"(Rust workspace\s+currently has \*\*)\d+( test entries\*\* \(including )\d+( doctests\))"
)
PARITY_RUST_AGAIN = re.compile(r"(The Rust suite is now at \*\*)\d+( entries\*\*)")
PARITY_PYTHON = re.compile(r"(The Python suite has \*\*)\d+( test files / )\d+( test functions\*\*\.)")
PARITY_PYTHON_AGAIN = re.compile(r"(The Python suite grew to )\d+( files / )\d+( tests)")
# Matrix rows: | `test_api_docs.py` | 1 | rustdoc ... |
PARITY_MATRIX_ROW = re.compile(r"^(\| `)(test_[a-z_]+\.py)(` \| )\d+( \|)", re.MULTILINE)

ROADMAP_RUST = re.compile(r"(- \*\*)\d+( Rust test entries\*\*, including \*\*)\d+( doctests\*\*)")
ROADMAP_PYTHON = re.compile(r"(\*\*)\d+( files / )\d+( tests\*\*)")


def cargo_list() -> str:
    command = ["cargo", "test", "--workspace", "--all-features", "--", "--list"]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        raise SystemExit(f"failed to run: {' '.join(command)}")
    return result.stdout


def rust_counts() -> tuple[int, int]:
    output = cargo_list()
    return len(TEST_ENTRY.findall(output)), len(DOCTEST_ENTRY.findall(output))


def python_counts(repo: Path) -> dict[str, int]:
    counts = {}
    for path in sorted((repo / "tests").glob("test_*.py")):
        counts[path.name] = len(
            re.findall(r"^\s*(?:async )?def test_", path.read_text(encoding="utf-8"), re.MULTILINE)
        )
    return counts


def sub_count(pattern: re.Pattern[str], text: str, values: tuple[int, ...]) -> str:
    """Replace the runs of digits in each match with ``values``, in order."""

    def replace(match: re.Match[str]) -> str:
        out = match.group(0)
        offset = 0
        for value in values:
            found = re.search(r"\d+", out[offset:])
            if found is None:
                break
            start, end = offset + found.start(), offset + found.end()
            out = out[:start] + str(value) + out[end:]
            offset = start + len(str(value))
        return out

    return pattern.sub(replace, text)


def update_parity(text: str, rust_entries: int, doctests: int, python: dict[str, int] | None) -> str:
    text = sub_count(PARITY_RUST, text, (rust_entries, doctests))
    text = sub_count(PARITY_RUST_AGAIN, text, (rust_entries,))
    if python is None:
        return text
    files, functions = len(python), sum(python.values())
    text = sub_count(PARITY_PYTHON, text, (files, functions))
    text = sub_count(PARITY_PYTHON_AGAIN, text, (files, functions))

    def row(match: re.Match[str]) -> str:
        count = python.get(match.group(2))
        if count is None:
            print(f"warning: {match.group(2)} is not in the Python suite", file=sys.stderr)
            return match.group(0)
        return f"{match.group(1)}{match.group(2)}{match.group(3)}{count}{match.group(4)}"

    return PARITY_MATRIX_ROW.sub(row, text)


def update_roadmap(text: str, rust_entries: int, doctests: int, python: dict[str, int] | None) -> str:
    text = sub_count(ROADMAP_RUST, text, (rust_entries, doctests))
    if python is not None:
        text = sub_count(ROADMAP_PYTHON, text, (len(python), sum(python.values())))
    return text


def report(path: Path, original: str, updated: str, check: bool) -> bool:
    """Write the document or describe the diff. Returns whether it was current."""
    if updated == original:
        return True
    if check:
        diff = difflib.unified_diff(
            original.splitlines(),
            updated.splitlines(),
            f"{path.name} (committed)",
            f"{path.name} (computed)",
            lineterm="",
            n=0,
        )
        print("\n".join(diff), file=sys.stderr)
        return False
    path.write_text(updated, encoding="utf-8")
    print(f"updated {path.relative_to(ROOT)}")
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when the documents are stale instead of rewriting them")
    parser.add_argument("--python-repo", type=Path, help="checkout of the Python reference repository")
    args = parser.parse_args()

    rust_entries, doctests = rust_counts()
    python = python_counts(args.python_repo) if args.python_repo else None

    current = True
    for path, update in ((PARITY_DOC, update_parity), (ROADMAP_DOC, update_roadmap)):
        original = path.read_text(encoding="utf-8")
        updated = update(original, rust_entries, doctests, python)
        current &= report(path, original, updated, args.check)

    summary = f"{rust_entries} Rust test entries, {doctests} doctests"
    if python is not None:
        summary += f", {len(python)} Python test files / {sum(python.values())} tests"
    if args.check:
        if not current:
            print(f"documents are stale ({summary}); run: python parity/update_parity_counts.py", file=sys.stderr)
            return 1
        print(f"documents are current ({summary})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
