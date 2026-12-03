import json
from pathlib import Path
from isis_report_lib.api import render_html, generate_csv, render_text

payload = {
  "meta": {
    "title": "Board Pack",
    "sub_title": "Sections and charts",
    "locale": "pt-BR",
    "printed_at": "2024-05-02 08:15",
  },
  "sections": [
    {"type": "toc", "title": "Sumário"},
    {"type": "text", "title": "Introdução", "paragraphs": ["Primeiro parágrafo.", "Segundo parágrafo."]},
    {"type": "kpi", "title": "Indicadores", "items": [
      {"label": "Receita", "value": 12345.67, "format_mask": "currency"},
      {"label": "Pedidos", "value": 42, "format_mask": "int"}
    ]},
    {"type": "table", "title": "Vendas", "layout": {
       "product": {"label": "Produto", "format_mask": "str", "alignment": "left"},
       "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"}
     }, "data": [
       {"product": "Caneta", "total": 10.5},
       {"product": "Lápis", "total": 2.25}
     ]},
    {"type": "chart", "title": "Tendência", "chart": {"kind": "line", "labels": ["Jan", "Fev", "Mar"], "values": [10, 20, 15], "color": "#0A2F46"}},
    {"type": "crosstab", "title": "Resumo", "data": [
       {"region": "Sul", "product": "A", "total": 10},
       {"region": "Sul", "product": "B", "total": 20},
       {"region": "Norte", "product": "A", "total": 5}
     ], "rows": "region", "columns": "product", "measure": "total", "function": "sum"}
  ]
}
out = {
  "payload": payload,
  "html": render_html(payload),
  "csv": generate_csv(payload),
  "text": render_text(payload),
}
(Path(__file__).resolve().parent.parent / "crates" / "isis-report-lib" / "tests" / "fixtures" / "golden" / "sections.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
print("wrote", len(out["html"]), len(out["csv"]), len(out["text"]))




