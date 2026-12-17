# Plano 0.3.0: I/O incremental e escala

## Objetivo

Deixar relatórios grandes mais baratos de ler e escrever sem mudar o modelo de
renderização: readers aceitam qualquer fonte `Read`/`BufRead`, writers miram
qualquer destino `Write`, limites falham cedo, e a CLI aceita stdin/stdout. O
dataset do relatório continua materializado para layouts, agregações, crosstabs
e gráficos.

## Escopo

### Dentro

- Adaptadores de entrada por reader para JSON, JSONL, TOON e CSV.
- Aplicação antecipada de `Limits` durante a leitura.
- Saída CSV, texto e XLSX por writer.
- Métodos de conveniência em `Report` que delegam aos writers.
- CLI `--input -` / `--output -` para os formatos que cabem em stream.
- Benchmarks de 100k linhas e budgets de performance.
- Docs, doctests e testes e2e de CLI.

### Fora

- Relatórios de memória constante em uma passada (layout, crosstab, gráficos e
  seções ainda precisam do dataset).
- Streaming de HTML/PDF; Minijinja e o Chromium materializam o documento.
- Adaptadores de streaming assíncronos.

## Esboço de API

```rust
pub struct ReadOptions {
    pub limits: Option<Limits>,
    pub delimiter: char,
}

pub fn from_json_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_jsonl_reader<R: BufRead>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_toon_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_csv_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value>;

impl Report {
    pub fn write_csv<W: Write>(&self, writer: W, options: CsvOptions) -> Result<()>;
    pub fn write_text<W: Write>(&self, writer: W, options: TextOptions) -> Result<()>;
    #[cfg(feature = "xlsx")]
    pub fn write_xlsx<W: Write + Send>(&self, writer: W, options: XlsxOptions) -> Result<()>;
}
```

Os pontos de entrada existentes `from_*`, `export_csv`, `render_text` e
`export_xlsx` permanecem e delegam aos caminhos novos.

## Status

- [x] M1 readers: `ReadOptions`, adaptadores JSON/JSONL/TOON/CSV por reader e
  limites antecipados (testes incluem aborto antes do EOF).
- [x] M2 writers: `write_csv`, `write_workbook`, `Report::write_csv`,
  `write_text` e `write_xlsx`; as APIs antigas delegam e as saídas são idênticas
  byte a byte.
- [x] M3 CLI stdin/stdout: `--input -`/`--output -` para CSV, texto e HTML;
  PDF/XLSX rejeitam stdout antes de renderizar.
- [x] M4 benchmarks de escala: carga Criterion de 100k linhas e budgets do
  `perf_check` para CSV/XLSX.
- [x] Release `0.3.0` via Trusted Publishing.

## CLI

```console
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
cat rows.csv   | isis-report generate - --input-format csv --format text -o -
```

- `-` significa stdin em `input` e stdout em `output`.
- CSV, texto e HTML podem ir para stdout.
- PDF e XLSX exigem caminho de arquivo; `-o -` é rejeitado para eles.
- O formato de entrada precisa ser explícito ao ler stdin (`auto` não infere
  extensão).

## Marcos

### M1: Readers

- Adicionar `ReadOptions` e os adaptadores por reader.
- Aplicar `max_rows` e `max_bytes` conforme os dados são consumidos, com a mesma
  semântica de `Limits` da validação de payload.
- Manter as funções por arquivo/string como wrappers.
- Testes: equivalência reader/arquivo/string, entrada malformada, aborto por
  limite.

### M2: Writers

- Refatorar `render_csv` e `build_workbook` em torno das primitivas `write_*`.
- Adicionar `Report::write_csv`, `write_text` e `write_xlsx`.
- Manter as funções `String`/`Vec<u8>` existentes como wrappers.
- Testes: equivalência byte a byte com as saídas antigas.

### M3: CLI stdin/stdout

- Detectar `-` para entrada/saída.
- Ler stdin com o reader adequado; escrever stdout nos formatos suportados.
- Rejeitar saída binária em stdout com erro claro.
- Testes e2e de CLI para JSONL→CSV, CSV→texto e casos de erro.

### M4: Escala e release

- Adicionar carga Criterion de 100k linhas para leitura JSONL, escrita CSV,
  escrita texto e escrita XLSX.
- Adicionar budgets em `examples/perf_check.rs` / `benches/budgets.json`.
- Documentar as APIs e adicionar doctests.
- Rodar cobertura, semver, docs e checagens de pacote.
- Publicar `0.3.0` via Trusted Publishing com o SBOM.

## Critérios de aceite

- [x] `from_json_reader`, `from_jsonl_reader`, `from_toon_reader` e
  `from_csv_reader_with_options` disponíveis e documentados.
- [x] Os limites abortam entradas grandes antes de materializar o payload
  completo.
- [x] `Report::write_csv` e `write_text` são idênticos byte a byte às APIs
  `String` existentes; `write_xlsx` produz um arquivo equivalente
  (assinatura/tamanho).
- [x] A CLI suporta `-` para stdin/stdout em CSV, texto e HTML; PDF/XLSX rejeitam
  stdout com erro claro.
- [x] Benchmarks de 100k linhas rodam na CI dentro do budget.
- [x] Cobertura acima de 90%, docs sem avisos e checks de semver passando.
- [x] `0.3.0` publicada via Trusted Publishing com o SBOM.

## Riscos

- **Semântica de limite:** limites de leitura e de payload precisam concordar;
  documentar se bytes significam bytes crus de entrada ou bytes serializados do
  payload.
- **Duplicação de API:** wrappers devem delegar, não reimplementar, para evitar
  drift.
- **Writer XLSX:** `save_to_writer` exige `Write + Send`; manter a API de buffer
  para quem precisa de `Vec<u8>`.
- **Ruído de benchmark:** cargas grandes podem ficar lentas ou instáveis na CI;
  manter budgets generosos e separados da suíte padrão.
- **Stdout da CLI:** formatos binários nunca podem corromper a saída do
  terminal.
