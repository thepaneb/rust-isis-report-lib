"""Generate the nested-group parity fixture from the Python reference."""

import json
from pathlib import Path

from isis_report_lib.api import generate_csv, render_html, render_text

payload = {
    "meta": {"title": "Order", "mode": "exact"},
    "layout": {
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "orders": {
            "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
            "total": {
                "label": "Total",
                "format_mask": "float",
                "alignment": "right",
                "aggregate": "sum",
            },
            "items": {
                "qty": {
                    "label": "Qty",
                    "format_mask": "int",
                    "alignment": "right",
                    "aggregate": "sum",
                },
                "unit_price": {"label": "Unit", "format_mask": "float", "alignment": "right"},
            },
        },
    },
    "data": [
        {
            "company": "ACME",
            "orders": [
                {
                    "order": 1,
                    "total": 4000,
                    "items": [
                        {"qty": 1, "unit_price": 1500},
                        {"qty": 2, "unit_price": 1250},
                    ],
                },
                {"order": 2, "total": 2000, "items": [{"qty": 4, "unit_price": 500}]},
            ],
        }
    ],
}

out = {
    "payload": payload,
    "html": render_html(payload),
    "csv": generate_csv(payload),
    "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "nested.json").write_text(
    json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8"
)
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))

