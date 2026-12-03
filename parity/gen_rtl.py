import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {
    "title": "تقرير المبيعات",
    "sub_title": "الربع الأول",
    "locale": "ar-EG",
    "direction": "rtl",
    "printed_at": "2024-04-01 10:30",
  },
  "layout": {
    "company": {"label": "الشركة", "format_mask": "str", "alignment": "right"},
    "orders": {
      "order": {"label": "الطلب", "format_mask": "int", "alignment": "left"},
      "total": {"label": "الإجمالي", "format_mask": "currency", "alignment": "left", "aggregate": "sum"}
    }
  },
  "data": [
    {"company": "أكمي", "orders": [{"order": 1, "total": 1234.5}, {"order": 2, "total": 99.9}]},
    {"company": "بيتا", "orders": [{"order": 3, "total": 500.0}]}
  ]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "rtl.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))



