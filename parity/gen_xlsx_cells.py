"""Generate the XLSX cell-level parity fixture from the Python reference."""

import datetime
import io
import json
from pathlib import Path

from openpyxl import load_workbook
from openpyxl.utils.datetime import to_excel

from isis_report_lib.api import generate_xlsx

HERE = Path(__file__).resolve().parent
GOLDEN = HERE.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden"
FIXTURES = ["simple", "nested", "sections", "formatting", "rtl", "missing", "footnotes"]


def color(value):
    if value is None:
        return None
    kind = getattr(value, "type", None)
    if kind == "rgb":
        return value.rgb
    if kind == "theme":
        return None if value.theme in (0, 1) else f"theme:{value.theme}"
    if kind == "indexed":
        return f"indexed:{value.indexed}"
    return None


def norm(value):
    if isinstance(value, (datetime.datetime, datetime.date)):
        return to_excel(value)
    return value


def extract(blob):
    workbook = load_workbook(io.BytesIO(blob), data_only=False)
    cells = []
    for sheet in workbook.worksheets:
        for row in sheet.iter_rows():
            for cell in row:
                if cell.value is None:
                    continue
                cells.append(
                    {
                        "sheet": sheet.title,
                        "ref": cell.coordinate,
                        "value": norm(cell.value),
                        "number_format": cell.number_format,
                        "bold": bool(cell.font.bold),
                        "italic": bool(cell.font.italic),
                        "font_color": color(cell.font.color),
                        "fill": color(cell.fill.fgColor) if cell.fill.fill_type == "solid" else None,
                        "border_top": cell.border.top.style,
                    }
                )
    return {"sheets": workbook.sheetnames, "cells": cells}


def main():
    fixtures = {}
    for name in FIXTURES:
        data = json.loads((GOLDEN / f"{name}.json").read_text(encoding="utf-8"))
        expected = extract(generate_xlsx(data["payload"]))
        fixtures[name] = {"payload": data["payload"], **expected}
        print(f"{name}: {len(expected['cells'])} cells, sheets={expected['sheets']}")
    (GOLDEN / "xlsx_cells.json").write_text(
        json.dumps(fixtures, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()


