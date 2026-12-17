# ADR 0005: Backend de PDF e pool de workers do Chromium

- Status: aceito
- Data: 2026-12-02

## Contexto

O backend Python usa Playwright para imprimir HTML em PDF. Playwright não é uma
dependência nativa do Rust; o `chromiumoxide` expõe o mesmo Chrome DevTools
Protocol por uma API Rust. Lançar um navegador novo por PDF é lento, mas um
`Browser` fica preso ao runtime Tokio que criou seu event handler, enquanto as
APIs síncrona e assíncrona podem rodar em runtimes diferentes. Artefatos de
debug e isolamento de rede precisam funcionar por render.

## Decisão

- Usar o Chromium via `chromiumoxide` + Tokio (feature `pdf`).
- Manter um pool de workers por processo. Cada worker tem:
  - uma thread de SO dedicada;
  - um runtime Tokio current-thread;
  - um `Browser` reutilizado e seu handler CDP;
  - um perfil `user-data-dir` exclusivo do Chromium.
- Despachar jobs ao worker com menos requisições em voo. Os jobs carregam HTML,
  `PdfOptions` e `allowed_hosts` validados; as respostas usam `oneshot`.
- Fazer health-check do navegador (`Browser.version`) antes de reusar; resetar e
  relançar quando desconectado. Fechar navegadores com timeout e remover perfis
  com retentativas.
- Fechar navegadores ociosos após `ISIS_REPORT_PDF_IDLE_SECS` (padrão 300 s, `0`
  desabilita); manter as threads vivas. `pdf_pool_stats()` reporta o estado do
  pool, lançamentos, renders e fechamentos por ociosidade.
- As páginas rodam com JavaScript desabilitado, service workers contornados,
  WebSockets bloqueados e HTTP(S) negado a menos que `allowed_hosts` liste o
  host.
- `debug_dir` grava `report.html`, `report.png` e um `trace.json` no formato real
  do Chrome Trace. O `DebugTrace` encerra o tracing tanto no sucesso quanto na
  falha.
- Manter um shim `weasyprint-cli` para ambientes sem Chromium. Ele rejeita RTL,
  `allowed_hosts`, `debug_dir`, page ranges/scale/timeout, templates de
  header/footer e recursos externos.
- `shutdown_pdf_pool()` fecha todos os navegadores e aguarda as threads; a CLI
  chama automaticamente.

## Consequências

- Renders de PDF aquecidos evitam o custo de lançamento do Chromium; renders
  concorrentes usam workers e perfis independentes.
- O pool é local ao processo; cada processo tem perfis isolados.
- Servidores de vida longa devem chamar `shutdown_pdf_pool()` no encerramento.
- Testes reais de PDF exigem Chrome e são ignorados por padrão; a CI roda a suíte
  completa em Linux, Windows e macOS.
