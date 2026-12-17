# Desempenho e escala

O projeto mantém um gate de desempenho em nível de smoke test na CI e um conjunto
de benchmarks criterion para medições. O gate pega regressões patológicas, não
pequenos desvios.

## Rodando as coisas

```console
# Gate da CI: carga fixa e budgets em JSON
cargo run --release -p isis-report-lib --features cli --example perf_check

# O mesmo, sem o trabalho de PDF no Chromium
cargo run --release -p isis-report-lib --features xlsx --example perf_check -- --no-pdf

# Medições
cargo bench -p isis-report-lib --features xlsx --bench pipeline
cargo bench -p isis-report-lib --features xlsx --bench large
cargo bench -p isis-report-lib --features pdf  --bench pdf
cargo bench -p isis-report-lib --features pdf  --bench attachments
cargo bench -p isis-report-lib --features pdf  --bench security

# Vazão de renderizadores (o job de performance da CI roda o modo fulgur com budget de 2 s)
cargo run --release -p isis-report-lib --features fulgur --example fulgur_throughput -- fulgur 5 2000
cargo run --release -p isis-report-lib --features fulgur --example fulgur_throughput -- chromium 5
```

Os budgets ficam em `crates/isis-report-lib/benches/budgets.json`. São
deliberadamente generosos porque os runners da CI são compartilhados.

## Últimos números locais (1.3.0)

| Medição | Tempo | Budget |
| --- | ---: | ---: |
| `render_html` (300 linhas) | 0.0090 s | 0.5 s |
| `generate_csv` | 0.0068 s | 0.5 s |
| `generate_xlsx` | 0.0067 s | 0.75 s |
| `large_csv` (100k linhas) | 1.63 s | 10 s |
| `large_html` (100k linhas) | 3.55 s | 10 s |
| `large_text` (100k linhas) | 1.64 s | 5 s |
| `large_xlsx` (100k linhas) | 1.71 s | 30 s |
| `generate_pdf` | 0.322 s | 12 s |
| `attach_list` | 0.0002 s | 0.5 s |
| `attach_extract` | 0.0003 s | 0.5 s |
| `generate_many_4` (4 PDFs, concorrência 2) | 0.74 s | 20 s |
| `generate_pdf_1a` | 0.337 s | 12 s |
| `generate_pdf_2a` | 0.260 s | 12 s |
| `generate_pdf_2u` | 0.192 s | 12 s |
| `generate_pdf_ua2` | 0.251 s | 12 s |
| `generate_pdf_a1b` | 0.193 s | 12 s |

São medianas de uma máquina Windows com o pool do Chromium aquecido; compare
medianas entre execuções, não amostras únicas.

## Comparação de renderizadores (board pack)

A feature `fulgur` adiciona um renderizador Rust puro ao lado do Chromium. No
board pack de demonstração (Windows, build debug, 5 renders aquecidos, pico do
working set da árvore de processos, medido com `examples/fulgur_throughput`):

| Métrica | Chromium | fulgur |
| --- | ---: | ---: |
| ms por render | 130 | 147 |
| Memória de pico | 573 MB | 6 MB |

O fulgur usa cerca de 95x menos memória com velocidade comparável em build sem
otimização. O [spike de HTML→PDF em Rust puro](spike-pure-rust-html-pdf.md) traz
os detalhes de conformidade: a saída PDF/UA-1 do fulgur falha hoje uma regra do
veraPDF, e PDF/A, anexos e criptografia não são suportados por ele.

## Cold start (board pack, Windows)

`examples/pool_cold_start` renderiza uma vez - criando o pool e lançando o
Chromium - e depois mais cinco:

| Execução | Primeiro render (pool + lançamento) | Render quente |
| --- | ---: | ---: |
| 1 | 1.51 s | 0.11 s |
| 2 | 0.54 s | 0.16 s |

O lançamento do navegador domina o primeiro render (0,5–1,5 s entre execuções,
dependendo do cache do sistema operacional); depois um render leva 0,11–0,16 s.
O pool mantém o navegador por `ISIS_REPORT_PDF_IDLE_SECS` (300 s por padrão), e
`shutdown_pdf_pool()` o fecha imediatamente.

## De onde vem a escala

- **I/O incremental.** As APIs `from_*_reader` e `write_*` fazem streaming em vez
  de materializar tudo: leitores CSV, JSONL, TOON e texto, e writers CSV, texto
  e XLSX.
- **Limites cedo.** `ReadOptions` e `Limits` abortam entrada grande demais
  durante a leitura, e as quotas do payload são aplicadas antes da modelagem. A
  checagem de bytes serializa em um counting writer, então um payload grande não
  é clonado em JSON e depois em um buffer completo só para ser medido.
- **Extração limitada.** A extração de anexos de PDF é limitada a 64 MiB por
  arquivo e 1024 arquivos por documento; listar anexos nunca descomprime os dados
  embutidos.
- **Guardas de profundidade.** Payload, layout, TOON e a travessia da árvore de
  estrutura têm profundidade limitada, então entrada aninhada falha fechado em
  vez de estourar a pilha.
- **Concorrência de PDF.** O Chromium roda em um pool de workers por processo; o
  trabalho de PDF não bloqueia o runtime do chamador, e `generate_many` reusa
  workers. Quatro PDFs com concorrência 2 levam 0,69 s, menos que quatro renders
  sequenciais de 0,26 s cada, porque o pool mantém os navegadores aquecidos e
  sobrepõe o trabalho.

## Limites conhecidos

- `generate_csv`/`generate_xlsx` devolvem a saída inteira em memória; use as
  variantes de writer (`Report::write_csv`, `write_text`, `write_xlsx`) para
  exportações grandes. A CLI faz streaming de CSV e texto; HTML ainda é
  renderizado como string.
- A extração de anexos mantém o arquivo descomprimido em memória (limitado),
  porque a biblioteca de PDF subjacente decodifica um stream como um buffer.
- A memória de renderização de PDF é dominada pelo Chromium, não por este crate.
