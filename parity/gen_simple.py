import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {
    "title": "Sales Report",
    "sub_title": "Q1 2024",
    "company": "ACME Corp",
    "locale": "pt-BR",
    "printed_at": "2024-04-01 10:30",
  },
  "layout": {
    "company": {"label": "Empresa", "format_mask": "str", "alignment": "left"},
    "orders": {
      "order": {"label": "Pedido", "format_mask": "int", "alignment": "right"},
      "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"},
      "status": {"label": "Status", "format_mask": "str", "alignment": "left"}
    }
  },
  "data": [
    {"company": "ACME", "orders": [
      {"order": 1, "total": 1234.5, "status": "ok"},
      {"order": 2, "total": 99.9, "status": "pending"}
    ]},
    {"company": "Beta", "orders": [
      {"order": 3, "total": 500.0, "status": "ok"}
    ]}
  ]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "simple.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))



