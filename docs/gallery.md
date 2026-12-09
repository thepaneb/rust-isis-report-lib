# Gallery

Real output generated from [`demo/board_pack.json`](../demo/board_pack.json) by
the `0.11.0` CLI. Every file below is committed and can be regenerated with the
commands in the [demo README](../demo/README.md).

![Board pack HTML preview](assets/gallery/board_pack.png)

## Outputs

| Output | File | Notes |
| --- | --- | --- |
| HTML | [board_pack.html](assets/gallery/board_pack.html) | Default template, sections and chart SVG |
| CSV | [board_pack.csv](assets/gallery/board_pack.csv) | One block per table, summary rows included |
| Text | [board_pack.txt](assets/gallery/board_pack.txt) | Visible-only text with the `REPORT DATA` boundary |
| XLSX | [board_pack.xlsx](assets/gallery/board_pack.xlsx) | Styled workbook, native chart and summary |
| PDF | [board_pack.pdf](assets/gallery/board_pack.pdf) | Chromium print, outline enabled |
| PDF/UA | [board_pack-ua.pdf](assets/gallery/board_pack-ua.pdf) | Tagged, accessible variant |
| PNG | [board_pack.png](assets/gallery/board_pack.png) | Headless Chrome screenshot of the HTML |

## What it shows

- A **table of contents** generated from the titled sections.
- **Text**, **KPI**, **table**, **chart** and **crosstab** sections in one
  composed document.
- Locale-aware formatting (`en-US`, USD) across HTML, CSV, XLSX and PDF.
- Totals and averages computed from the layout aggregates.

## Regenerate

```console
out=docs/assets/gallery
isis-report generate demo/board_pack.json --format html  -o "$out/board_pack.html"
isis-report generate demo/board_pack.json --format csv   -o "$out/board_pack.csv"
isis-report generate demo/board_pack.json --format text  -o "$out/board_pack.txt"
isis-report generate demo/board_pack.json --format xlsx  -o "$out/board_pack.xlsx"
isis-report generate demo/board_pack.json --format pdf   -o "$out/board_pack.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-ua -o "$out/board_pack-ua.pdf"
```

The PNG is a headless Chrome screenshot of `board_pack.html`:

```console
chrome --headless=new --screenshot="$out/board_pack.png" --window-size=1100,1800 "file:///$PWD/$out/board_pack.html"
```
