# Galeria

Saída real gerada a partir do
[`demo/board_pack.json`](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/board_pack.json)
pela CLI `isis-report`. Cada arquivo abaixo está no repositório e pode ser
regenerado com os comandos do
[README do demo](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/README.md).

![Prévia HTML do board pack](../assets/gallery/board_pack.png)

## Saídas

| Saída | Arquivo | Observações |
| --- | --- | --- |
| HTML | [board_pack.html](../assets/gallery/board_pack.html) | Template padrão, seções e SVG do gráfico |
| CSV | [board_pack.csv](../assets/gallery/board_pack.csv) | Um bloco por tabela, com linhas de resumo |
| Texto | [board_pack.txt](../assets/gallery/board_pack.txt) | Texto visível com a delimitação `REPORT DATA` |
| XLSX | [board_pack.xlsx](../assets/gallery/board_pack.xlsx) | Planilha estilizada, gráfico nativo e resumo |
| PDF | [board_pack.pdf](../assets/gallery/board_pack.pdf) | Impressão do Chromium, outline habilitado |
| PDF/UA-1 | [board_pack-ua.pdf](../assets/gallery/board_pack-ua.pdf) | Marcado e validado pelo veraPDF `ua1` |
| PDF/UA-2 | [board_pack-ua2.pdf](../assets/gallery/board_pack-ua2.pdf) | Estrutura PDF 2.0, validada pelo veraPDF `ua2` |
| PDF/A-1a | [board_pack-1a.pdf](../assets/gallery/board_pack-1a.pdf) | PDF 1.4 marcado, validado pelo veraPDF `1a` |
| PDF/A-1b | [board_pack-a1b.pdf](../assets/gallery/board_pack-a1b.pdf) | PDF 1.4 com streams CIDSet, validado pelo veraPDF `1b` |
| PDF/A-2a | [board_pack-2a.pdf](../assets/gallery/board_pack-2a.pdf) | PDF 1.7 acessível, validado pelo veraPDF `2a` |
| PDF/A-2u | [board_pack-2u.pdf](../assets/gallery/board_pack-2u.pdf) | PDF 1.7 Unicode, validado pelo veraPDF `2u` |
| PDF/A-3u | [board_pack-3u.pdf](../assets/gallery/board_pack-3u.pdf) | Unicode com o payload anexado, validado pelo veraPDF `3u` |
| PDF/A-4e + PDF/UA-2 | [board_pack-4e-ua2.pdf](../assets/gallery/board_pack-4e-ua2.pdf) | Payload anexado; validado pelo veraPDF `4e` e `ua2` |
| PNG | [board_pack.png](../assets/gallery/board_pack.png) | Screenshot headless do HTML |

## O que mostra

- Um **sumário** gerado a partir das seções com título.
- Seções de **texto**, **KPI**, **tabela**, **gráfico** e **crosstab** em um
  documento composto.
- Formatação por locale (`en-US`, USD) em HTML, CSV, XLSX e PDF.
- Totais e médias calculados pelos agregados do layout.
- Os modos de conformidade PDF: PDF/UA-1, PDF/UA-2 e a matriz PDF/A (veja
  [pdf-conformance.md](pdf-conformance.md)).

## Regenerar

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

O PNG é um screenshot headless do `board_pack.html`:

```console
chrome --headless=new --screenshot="$out/board_pack.png" --window-size=1100,1800 "file:///$PWD/$out/board_pack.html"
```
