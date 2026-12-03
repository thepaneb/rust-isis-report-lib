import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {"title": "Footnotes", "source_note": "Source: ERP."},
  "layout": {
    "total": {"label": "Total", "format_mask": "float", "alignment": "right", "footnote": "Audited figures."},
    "status": {"label": "Status", "format_mask": "str", "alignment": "left", "footnote": {"mark": "†", "text": "As of closing."}}
  },
  "data": [{"total": 10, "status": "A"}]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "footnotes.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))

