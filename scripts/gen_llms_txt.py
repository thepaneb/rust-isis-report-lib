#!/usr/bin/env python3
"""Generate ``docs/llms.txt`` from the book summary.

The file follows the llms.txt convention: a short project header plus one
Markdown link per book page, in summary order, pointing at the published site.

    python scripts/gen_llms_txt.py            # rewrite docs/llms.txt
    python scripts/gen_llms_txt.py --check    # fail when it is stale
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SUMMARY = ROOT / "docs" / "SUMMARY.md"
OUTPUT = ROOT / "docs" / "llms.txt"
BASE_URL = "https://thepaneb.github.io/rust-isis-report-lib/book/"
ENTRY = re.compile(r"^\s*-\s+\[(?P<title>[^\]]+)\]\((?P<path>[^)]+)\)")
PART = re.compile(r"^#\s+(?P<title>.+)$")


def page_url(path: str) -> str:
    if path.endswith("README.md"):
        path = path[: -len("README.md")] + "index.md"
    return BASE_URL + path[: -len(".md")] + ".html"


def header() -> list[str]:
    book = (ROOT / "book.toml").read_text(encoding="utf-8")
    title = re.search(r'^title = "(.*)"$', book, re.MULTILINE)
    description = re.search(r'^description = "(.*)"$', book, re.MULTILINE)
    return [
        f"# {title.group(1) if title else 'isis-report-lib'}",
        "",
        f"> {description.group(1) if description else ''}",
        "",
    ]


def generate() -> str:
    lines = header()
    for line in SUMMARY.read_text(encoding="utf-8").splitlines():
        part = PART.match(line.strip())
        if part and not line.startswith("  "):
            if part.group("title").strip().lower() == "summary":
                continue
            if lines and lines[-1] != "":
                lines.append("")
            lines.extend([f"## {part.group('title')}", ""])
            continue
        entry = ENTRY.match(line)
        if entry:
            indent = "  " if line.startswith("  ") else ""
            lines.append(f"{indent}- [{entry.group('title')}]({page_url(entry.group('path'))})")
    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when docs/llms.txt is stale")
    args = parser.parse_args()

    generated = generate()
    if args.check:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.exists() else ""
        if current != generated:
            print("docs/llms.txt is stale; run: python scripts/gen_llms_txt.py", file=sys.stderr)
            return 1
        print("docs/llms.txt is current")
        return 0
    OUTPUT.write_text(generated, encoding="utf-8")
    print(f"wrote {OUTPUT.relative_to(ROOT)} ({generated.count(chr(10))} lines)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
