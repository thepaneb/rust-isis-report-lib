import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {
    "title": "Formatting",
    "locale": "en-US",
    "currency": "USD",
    "printed_at": "2024-06-03 09:00",
    "source_note": "Source: ERP.",
  },
  "layout": {
    "name": {"label": "Name", "format_mask": "str", "alignment": "left"},
    "amount": {
      "label": "Amount", "format_mask": "currency", "alignment": "right",
      "aggregate": "sum", "footnote": "Audited figures.",
      "cell_rules": [{"lt": 0, "color": "#C00000", "bold": True}]
    },
    "score": {
      "label": "Score", "format_mask": "float", "alignment": "right",
      "color_scale": {"min": "#000000", "max": "#FFFFFF"}, "data_bar": True
    },
    "status": {"label": "Status", "format_mask": "str", "alignment": "left", "footnote": {"mark": "†", "text": "As of closing."}}
  },
  "data": [
    {"name": "Alpha", "amount": 1200.5, "score": 0, "status": "ok"},
    {"name": "Beta", "amount": -50.0, "score": 5, "status": "late"},
    {"name": "Gamma", "amount": 300.0, "score": 10, "status": "ok"}
  ]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "formatting.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))



