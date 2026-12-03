import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {"title": "Missing data", "empty_text": "No data at all"},
  "layout": {
    "name": {"label": "Name", "format_mask": "str", "alignment": "left"},
    "status": {
      "label": "Status", "format_mask": "str", "alignment": "left",
      "missing_text": "unknown", "substitutions": {"A": "Active"}
    },
    "orders": {
      "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
      "empty_text": "No orders in the period"
    }
  },
  "data": [
    {"name": "x", "status": None, "orders": []},
    {"name": "y", "status": "A", "orders": []}
  ]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "missing.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))

