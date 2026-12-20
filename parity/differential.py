#!/usr/bin/env python3
"""Differential fuzzing: the Python reference against the Rust binary.

Generates random payloads from a seed, renders them with both implementations
and compares the HTML, CSV, plain-text, Markdown, JSON and JSONL outputs byte
for byte. Mismatching cases are written to ``target/differential/<case>/``
(payload plus both outputs) for inspection.

    cargo build -p isis-report-lib --features cli
    python parity/differential.py --python-repo ../isis-report-lib

The Python checkout needs its runtime dependencies installed (the same ones
the parity generators use).
"""

from __future__ import annotations

import argparse
import json
import random
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "target" / "differential"

# Known engine differences, normalized before comparing:
# - minijinja escapes `/` as `&#x2f;` and quotes as `&quot;`; Jinja2/markupsafe
#   emits `&#34;` for quotes and leaves `/` alone. Both are valid HTML.
KNOWN_DIFFERENCES = [(re.compile(r"&#x2f;"), "/"), (re.compile(r"&#34;"), "&quot;")]


def normalize(text: str, kind: str) -> str:
    if kind != "html":
        return text
    for pattern, replacement in KNOWN_DIFFERENCES:
        text = pattern.sub(replacement, text)
    return text

MASKS = ["str", "int", "float", "currency", "percent", "bool"]
AGGREGATES = [None, "sum", "count", "avg", "min", "max", "median", "distinct"]
ALIGNMENTS = [None, "left", "right", "center"]
LOCALES = ["en-US", "pt-BR", "de-DE", "fr-FR", "ja-JP"]
SCALARS = [
    None,
    0,
    1,
    -1,
    42,
    3.5,
    -2.25,
    1e6,
    "",
    "text",
    "açúcar",
    "日本語",
    'quoted "value"',
    "<script>alert(1)</script>",
    True,
    False,
]


def random_field(rng: random.Random) -> dict:
    field = {"label": rng.choice(["Name", "Total", "Data", "Observação", "値"]), "format_mask": rng.choice(MASKS)}
    aggregate = rng.choice(AGGREGATES)
    if aggregate:
        field["aggregate"] = aggregate
    alignment = rng.choice(ALIGNMENTS)
    if alignment:
        field["alignment"] = alignment
    if rng.random() < 0.15:
        field["visible"] = False
    if rng.random() < 0.15:
        field["missing_text"] = rng.choice(["-", "n/a", ""])
    return field


def random_row(rng: random.Random, columns: list[str]) -> dict:
    return {column: rng.choice(SCALARS) for column in columns}


def force_float_aggregates(fields: dict, rows: list[dict]) -> None:
    """Seed one float into every numeric aggregate column.

    The Rust port aggregates all-Int/Decimal inputs in exact ``Decimal`` while
    the Python reference converts to ``float``. Putting one float in the column
    makes both take the float path, so the rest of the output (not the known
    exactness difference) is compared byte for byte.
    """
    if not rows:
        return
    for key, definition in fields.items():
        if key.startswith("$") or not isinstance(definition, dict):
            continue
        if "label" in definition:
            if definition.get("aggregate") in ("sum", "avg", "min", "max", "median"):
                rows[0][key] = 3.5
        else:
            for row in rows:
                children = [child for child in row.get(key, []) if isinstance(child, dict)]
                force_float_aggregates(definition, children)


def random_case(rng: random.Random) -> dict:
    meta = {
        "title": rng.choice(["Sales", "Vendas", "Relatório", "Report"]),
        "locale": rng.choice(LOCALES),
    }
    if rng.random() < 0.3:
        meta["direction"] = "rtl"
    if rng.random() < 0.3:
        meta["sub_title"] = "2026"
    if rng.random() < 0.2:
        meta["mode"] = "gray"

    flat = [f"f{index}" for index in range(rng.randint(1, 4))]
    layout = {column: random_field(rng) for column in flat}
    nested = rng.random() < 0.4
    children = [f"c{index}" for index in range(rng.randint(1, 3))]
    if nested:
        layout["items"] = {child: random_field(rng) for child in children}
        layout["items"]["$order_by"] = rng.choice(["c0", "-c0"])
    rows = []
    for _ in range(rng.randint(0, 8)):
        row = random_row(rng, flat)
        if nested:
            row["items"] = [random_row(rng, children) for _ in range(rng.randint(0, 3))]
        rows.append(row)
    force_float_aggregates(layout, rows)
    return {"meta": meta, "layout": layout, "data": rows}


def rust_output(binary: Path, payload: dict, kind: str) -> str:
    OUT.mkdir(parents=True, exist_ok=True)
    path = OUT / "payload.json"
    path.write_text(json.dumps(payload), encoding="utf-8")
    if kind in ("html", "text"):
        command = [str(binary), "render", str(path), "--format", kind]
    else:
        command = [str(binary), "generate", str(path), "--format", kind, "-o", "-"]
    result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8")
    if result.returncode != 0:
        raise RuntimeError(f"rust failed ({result.returncode}): {result.stderr.strip()}")
    return result.stdout


def python_output(library, payload: dict, kind: str) -> str:
    if kind == "html":
        return library.render_html(payload)
    if kind == "text":
        return library.render_text(payload)
    if kind == "csv":
        return library.generate_csv(payload)
    if kind == "markdown":
        return library.generate_markdown(payload)
    if kind == "json":
        return library.generate_json(payload)
    if kind == "jsonl":
        return library.generate_jsonl(payload)
    raise ValueError(f"Unknown differential format: {kind}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python-repo", type=Path, required=True, help="checkout of the Python reference repository")
    parser.add_argument("--rust-bin", type=Path, help="isis-report binary (default: target/debug/isis-report[.exe])")
    parser.add_argument("--cases", type=int, default=50)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--formats", default="html,csv,text,markdown,json,jsonl")
    parser.add_argument("--max-failures", type=int, default=3)
    args = parser.parse_args()

    sys.path.insert(0, str(args.python_repo / "src"))
    import isis_report_lib as library

    binary = args.rust_bin or ROOT / "target" / "debug" / ("isis-report.exe" if sys.platform == "win32" else "isis-report")
    if not binary.exists():
        print(f"missing {binary}; run: cargo build -p isis-report-lib --features cli", file=sys.stderr)
        return 2

    rng = random.Random(args.seed)
    formats = [kind.strip() for kind in args.formats.split(",") if kind.strip()]
    failures = 0
    for case in range(args.cases):
        payload = random_case(rng)
        for kind in formats:
            try:
                expected = python_output(library, payload, kind)
            except Exception as error:  # noqa: BLE001 - the generator can produce invalid payloads
                expected = f"<python error: {error}>"
            try:
                actual = rust_output(binary, payload, kind)
            except RuntimeError as error:
                actual = f"<rust error: {error}>"
            if expected.startswith("<python error") and actual.startswith("<rust error"):
                # Both rejected the case: the payload generator can produce invalid input.
                continue
            if normalize(expected, kind) != normalize(actual, kind):
                failures += 1
                directory = OUT / f"case-{case}-{kind}"
                directory.mkdir(parents=True, exist_ok=True)
                (directory / "payload.json").write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
                (directory / "python.out").write_text(expected, encoding="utf-8")
                (directory / "rust.out").write_text(actual, encoding="utf-8")
                print(f"case {case} [{kind}] differs ({directory.relative_to(ROOT)})")
                if failures >= args.max_failures:
                    print(f"stopping after {failures} failures", file=sys.stderr)
                    return 1
    print(f"{args.cases} cases x {len(formats)} formats: {failures} differences" + ("" if failures else " - all identical"))
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
