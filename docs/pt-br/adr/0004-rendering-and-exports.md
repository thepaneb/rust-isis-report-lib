# ADR 0004: Renderização HTML e exportações tabulares

- Status: aceito
- Data: 2026-12-02

## Contexto

A biblioteca de referência renderiza relatórios com templates Jinja e exporta os
mesmos dados para HTML, CSV, texto puro e XLSX. HTML é entrada não confiável;
XLSX precisa manter números/datas nativos, gráficos, data bars e notas; texto
puro é destinado a consumo por LLM/terminal e precisa de uma fronteira de dados
clara.

## Decisão

- Renderizar HTML com `minijinja` e templates embutidos (`base.jinja`,
  `tabular.jinja`, `sections.jinja`, `tabular_sections.jinja`).
- Habilitar autoescape HTML globalmente; só SVG/markup validado e atributos
  `src` de data-URI validados são marcados como seguros.
- Permitir um `template_dir` customizado sobreposto aos templates embutidos;
  rejeitar caminhos inexistentes ou que escapem do diretório.
- Resolver `var(--name[, fallback])` a partir de `:root` antes do inline
  opcional de CSS (feature `email` via `css-inline`); remover folhas `<link>`
  remotas.
- Exportar CSV com formatação por locale, opções de delimitador/BOM e guarda
  contra fórmulas; exportar texto com `PREAMBLE`/`FOOTER` e sanitização de
  caracteres de controle.
- Montar XLSX com `rust_xlsxwriter`: números/datas nativos, máscaras de
  moeda/percentual, painéis congelados, autofiltro, títulos de impressão,
  notas/rodapés, gráficos nativos e data bars condicionais.

## Consequências

- Um único pipeline `Value`/layout alimenta toda saída, então os testes de
  paridade podem conferir HTML, CSV, texto e XLSX do mesmo payload.
- Templates customizados mantêm o ponto de extensão do Python sem permitir
  injeção de template.
- Diferenças de estilo/máscara no XLSX são detectáveis célula a célula nos testes
  de paridade.
