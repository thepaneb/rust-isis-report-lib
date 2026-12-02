import io, json, datetime
from pathlib import Path
from openpyxl import load_workbook
from openpyxl.utils.datetime import to_excel
from isis_report_lib.api import generate_xlsx

payload = {
  "meta": {
    "title": "Cells",
    "locale": "en-US",
    "currency": "USD",
    "printed_at": "2024-06-03 09:00",
    "source_note": "Source: ERP.",
  },
  "layout": {
    "name": {"label": "Name", "format_mask": "str", "alignment": "left"},
    "amount": {"label": "Amount", "format_mask": "currency", "alignment": "right", "aggregate": "sum", "footnote": "Audited."},
    "status": {"label": "Status", "format_mask": "str", "alignment": "left"},
    "score": {"label": "Score", "format_mask": "float", "alignment": "right", "data_bar": True, "color_scale": {"min": "#000000", "max": "#FFFFFF"}}
  },
  "data": [
    {"name": "Alpha", "amount": 1200.5, "status": "ok", "score": 0},
    {"name": "Beta", "amount": -50, "status": "late", "score": 10}
  ]
}

wb = load_workbook(io.BytesIO(generate_xlsx(payload)))

def color(value):
    if value is None:
        return None
    if getattr(value, "type", None) == "rgb":
        return value.rgb
    if getattr(value, "type", None) == "theme":
        return None if value.theme == 1 else f"theme:{value.theme}"
    if getattr(value, "type", None) == "indexed":
        return f"indexed:{value.indexed}"
    return None

def norm(value):
    if isinstance(value, (datetime.datetime, datetime.date)):
        return to_excel(value)
    return value

out = {"payload": payload, "sheets": wb.sheetnames, "cells": []}
for ws in wb.worksheets:
    for row in ws.iter_rows():
        for cell in row:
            if cell.value is None:
                continue
            out["cells"].append({
                "sheet": ws.title,
                "ref": cell.coordinate,
                "value": norm(cell.value),
                "number_format": cell.number_format,
                "bold": bool(cell.font.bold),
                "italic": bool(cell.font.italic),
                "font_color": color(cell.font.color),
                "fill": color(cell.fill.fgColor) if cell.fill.fill_type == "solid" else None,
                "border_top": cell.border.top.style,
            })

print(json.dumps({"sheets": out["sheets"], "cells": out["cells"][:10]}, ensure_ascii=False, indent=2))
(Path(__file__).resolve().parent / "golden" / "xlsx_cells.json").write_text(
    json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8"
)
print("cells:", len(out["cells"]))


