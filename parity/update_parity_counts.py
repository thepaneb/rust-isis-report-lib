#!/usr/bin/env python3
"""Refresh the test counts in ``docs/parity.md`` from the real suites.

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
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PARITY_DOC = ROOT / "docs" / "parity.md"

# Test entries listed by libtest end with ": test"; doctests look like
# "crates/.../src/lib.rs - inputs::from_json_str (line 299): test".
TEST_ENTRY = re.compile(r": test$", re.MULTILINE)
DOCTEST_ENTRY = re.compile(r"\.rs - .*\(line \d+\): test$", re.MULTILINE)

PYTHON_COUNTS = re.compile(
    r"(The Python suite has \*\*)\d+( test files / )\d+( test functions\*\*\.)"
)
PYTHON_GREW = re.compile(r"(The Python suite grew to )\d+( files / )\d+( tests)")
# Matrix rows: | `test_api_docs.py` | 1 | rustdoc ... |
MATRIX_ROW = re.compile(r"^(\| \`)(test_[a-z_]+\.py)(\` \| )\d+( \|)", re.MULTILINE)
RUST_ENTRIES = re.compile(
    r"(Rust workspace\s+currently has \*\*)\d+( test entries\*\* \(including )\d+( doctests\))"
)
RUST_SUITE = re.compile(r"(The Rust suite is now at \*\*)\d+( entries\*\*)")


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


def update_python(text: str, repo: Path) -> str:
    counts = python_counts(repo)
    files, functions = len(counts), sum(counts.values())
    text = PYTHON_COUNTS.sub(rf"\g<1>{files}\g<2>{functions}\g<3>", text)
    text = PYTHON_GREW.sub(rf"\g<1>{files}\g<2>{functions}\g<3>", text)

    def row(match: re.Match[str]) -> str:
        count = counts.get(match.group(2))
        if count is None:
            print(f"warning: {match.group(2)} is not in the Python suite", file=sys.stderr)
            return match.group(0)
        return f"{match.group(1)}{match.group(2)}{match.group(3)}{count}{match.group(4)}"

    return MATRIX_ROW.sub(row, text)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when the document is stale instead of rewriting it")
    parser.add_argument("--python-repo", type=Path, help="checkout of the Python reference repository")
    args = parser.parse_args()

    rust_entries, doctests = rust_counts()
    text = PARITY_DOC.read_text(encoding="utf-8")

    if args.python_repo:
        text = update_python(text, args.python_repo)

    text = RUST_ENTRIES.sub(rf"\g<1>{rust_entries}\g<2>{doctests}\g<3>", text)
    text = RUST_SUITE.sub(rf"\g<1>{rust_entries}\g<2>", text)

    original = PARITY_DOC.read_text(encoding="utf-8")
    if args.check:
        if text != original:
            import difflib

            diff = difflib.unified_diff(
                original.splitlines(),
                text.splitlines(),
                "docs/parity.md (committed)",
                "docs/parity.md (computed)",
                lineterm="",
                n=0,
            )
            print("\n".join(diff), file=sys.stderr)
            print(
                f"docs/parity.md is stale ({rust_entries} Rust test entries, {doctests} doctests); "
                "run: python parity/update_parity_counts.py",
                file=sys.stderr,
            )
            return 1
        print(f"docs/parity.md is current ({rust_entries} Rust test entries, {doctests} doctests)")
        return 0

    if text != original:
        PARITY_DOC.write_text(text, encoding="utf-8")
        print(f"updated {PARITY_DOC.relative_to(ROOT)} ({rust_entries} Rust test entries, {doctests} doctests)")
    else:
        print(f"no changes ({rust_entries} Rust test entries, {doctests} doctests)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
