# Examples

## Tabular report with a total

```json
{
  "meta": {"title": "Sales", "locale": "en-US", "currency": "USD"},
  "layout": {
    "product": {"label": "Product", "format_mask": "str"},
    "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
  },
  "data": [{"product": "Pen", "total": 12.5}, {"product": "Pencil", "total": 3.0}]
}
```

## Board pack sections

```json
{
  "meta": {"title": "Q4", "locale": "en-US"},
  "sections": [
    {"type": "toc", "title": "Contents"},
    {"type": "text", "title": "Highlights", "paragraphs": ["Revenue grew 18%."]},
    {"type": "kpi", "title": "Key figures", "items": [{"label": "Revenue", "value": 482500.0, "format_mask": "currency"}]},
    {"type": "table", "title": "By product", "layout": {"product": {"label": "Product"}}, "data": [{"product": "Analytics"}]},
    {"type": "chart", "title": "Quarterly", "chart": {"kind": "area", "labels": ["Q1", "Q2"], "values": [310000, 355000]}},
    {"type": "crosstab", "title": "Orders", "rows": "region", "columns": "quarter", "measure": "orders", "function": "sum",
     "data": [{"region": "North", "quarter": "Q3", "orders": 210}, {"region": "North", "quarter": "Q4", "orders": 260}]}
  ]
}
```

## Theme, missing fields and exact rounding

```json
{
  "meta": {"title": "Orders", "locale": "en-US", "theme": {"brand_color": "#0b5c8a"}},
  "layout": {
    "product": {"label": "Product", "format_mask": "str"},
    "note": {"label": "Note", "hide_if_missing": true},
    "amount": {"label": "Amount", "format_mask": "currency", "aggregate": "sum", "rounding": "half_up", "decimal": true}
  },
  "data": [
    {"product": "Pen", "amount": 12.345},
    {"product": "Pencil", "note": "Backorder", "amount": 3.0}
  ]
}
```

## Funnel and histogram charts

```json
{
  "meta": {"title": "Charts", "locale": "en-US"},
  "sections": [
    {"type": "chart", "title": "Pipeline", "chart": {"kind": "funnel", "labels": ["Leads", "Qualified", "Won"], "values": [120, 45, 18]}},
    {"type": "chart", "title": "Scores", "chart": {"kind": "histogram", "values": [1, 2, 2, 3, 4, 5, 6], "bins": 3}}
  ]
}
```

## RTL and localized numbers

```json
{
  "meta": {"title": "التقرير", "locale": "ar-EG", "direction": "rtl"},
  "layout": {"total": {"label": "الإجمالي", "format_mask": "currency", "alignment": "right"}},
  "data": [{"total": 1234.5}]
}
```

## Nested groups with a detail list

```json
{
  "meta": {"title": "Orders"},
  "layout": {
    "company": {"label": "Company", "format_mask": "str"},
    "orders": {
      "$title": "Items",
      "order": {"label": "Code", "format_mask": "int"},
      "amount": {"label": "Amount", "format_mask": "currency", "aggregate": "sum"}
    }
  },
  "data": [{"company": "ACME", "orders": [{"order": 1, "amount": 10.1}, {"order": 2, "amount": 20.2}]}]
}
```

Any payload can be exported to Markdown/JSON/JSONL with
`isis-report generate --format ...`, validated with `isis-report validate
--json`, and compared with `isis-report diff`.
