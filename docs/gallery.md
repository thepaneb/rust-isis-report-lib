# Gallery

Real output generated from [`demo/board_pack.json`](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/board_pack.json) by
the `isis-report` CLI. Every file below is committed and can be regenerated with
the commands in the [demo README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/README.md).

![Board pack HTML preview](assets/gallery/board_pack.png)

## Outputs

| Output | File | Notes |
| --- | --- | --- |
| HTML | [board_pack.html](assets/gallery/board_pack.html) | Default template, sections and chart SVG |
| CSV | [board_pack.csv](assets/gallery/board_pack.csv) | One block per table, summary rows included |
| Text | [board_pack.txt](assets/gallery/board_pack.txt) | Visible-only text with the `REPORT DATA` boundary |
| XLSX | [board_pack.xlsx](assets/gallery/board_pack.xlsx) | Styled workbook, native chart and summary |
| PDF | [board_pack.pdf](assets/gallery/board_pack.pdf) | Chromium print, outline enabled |
| PDF/UA-1 | [board_pack-ua.pdf](assets/gallery/board_pack-ua.pdf) | Tagged and validated by veraPDF `ua1` |
| PDF/UA-2 | [board_pack-ua2.pdf](assets/gallery/board_pack-ua2.pdf) | PDF 2.0 structure, validated by veraPDF `ua2` |
| PDF/A-1a | [board_pack-1a.pdf](assets/gallery/board_pack-1a.pdf) | Tagged PDF 1.4, validated by veraPDF `1a` |
| PDF/A-1b | [board_pack-a1b.pdf](assets/gallery/board_pack-a1b.pdf) | PDF 1.4 with CIDSet streams, validated by veraPDF `1b` |
| PDF/A-2a | [board_pack-2a.pdf](assets/gallery/board_pack-2a.pdf) | Accessible PDF 1.7, validated by veraPDF `2a` |
| PDF/A-2u | [board_pack-2u.pdf](assets/gallery/board_pack-2u.pdf) | Unicode PDF 1.7, validated by veraPDF `2u` |
| PDF/A-3u | [board_pack-3u.pdf](assets/gallery/board_pack-3u.pdf) | Unicode with the payload attached, validated by veraPDF `3u` |
| PDF/A-4e + PDF/UA-2 | [board_pack-4e-ua2.pdf](assets/gallery/board_pack-4e-ua2.pdf) | Attached payload; validated by veraPDF `4e` and `ua2` |
| PNG | [board_pack.png](assets/gallery/board_pack.png) | Headless Chrome screenshot of the HTML |

## What it shows

- A **table of contents** generated from the titled sections.
- **Text**, **KPI**, **table**, **chart** and **crosstab** sections in one
  composed document.
- Locale-aware formatting (`en-US`, USD) across HTML, CSV, XLSX and PDF.
- Totals and averages computed from the layout aggregates.
- The PDF conformance modes: PDF/UA-1, PDF/UA-2 and the PDF/A matrix
  (see [pdf-conformance.md](pdf-conformance.md)).

## Regenerate

```console
out=docs/assets/gallery
isis-report generate demo/board_pack.json --format html  -o "$out/board_pack.html"
isis-report generate demo/board_pack.json --format csv   -o "$out/board_pack.csv"
isis-report generate demo/board_pack.json --format text  -o "$out/board_pack.txt"
isis-report generate demo/board_pack.json --format xlsx  -o "$out/board_pack.xlsx"
isis-report generate demo/board_pack.json --format pdf   -o "$out/board_pack.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-ua -o "$out/board_pack-ua.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-ua-2 -o "$out/board_pack-ua2.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 1b -o "$out/board_pack-a1b.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 1a -o "$out/board_pack-1a.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 2a -o "$out/board_pack-2a.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 2u -o "$out/board_pack-2u.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 3u --attach demo/board_pack.json -o "$out/board_pack-3u.pdf"
isis-report generate demo/board_pack.json --format pdf --pdf-a 4e --pdf-ua-2 \
  --attach demo/board_pack.json -o "$out/board_pack-4e-ua2.pdf"
```

The PNG is a headless Chrome screenshot of `board_pack.html`:

```console
chrome --headless=new --screenshot="$out/board_pack.png" --window-size=1100,1800 "file:///$PWD/$out/board_pack.html"
```
