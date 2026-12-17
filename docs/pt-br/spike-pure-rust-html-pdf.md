# Spike: backend HTML→PDF em Rust puro

Status: pesquisa e experimento parcial - a porta `PdfRenderer` já tem uma
implementação `fulgur` opcional; a comparação completa continua no roadmap.

## Por que olhar

O backend Chromium é a única dependência pesada de runtime do crate: um
processo de navegador por worker do pool, uma imagem de container grande e saída
que pode mudar entre versões do Chromium. Um renderizador determinístico e
in-process cortaria o custo operacional, tornaria relatórios assinados
reproduzíveis e abriria caminho para um alvo `wasm` nas exportações
HTML/CSV/texto.

## O que existe (revisado em dezembro de 2026)

| Stack | O que é | Paged media | Determinístico | Notas |
| --- | --- | --- | --- | --- |
| **fulgur** (Blitz + Krilla) | Biblioteca e CLI HTML/CSS → PDF | Sim: quebra de página, `break-*`, órfãs/viúvas, margin boxes GCPM, running headers/footers | Sim, exceto fallback de fonte do sistema | MiniJinja embutido, PDF marcado/PDF/UA-1, subsetting de fontes, MSRV 1.89 |
| **Typst** | Linguagem e engine de tipografia | Sim (nativa) | Sim | Sem entrada HTML: a *exportação* HTML é experimental; converter HTML para markup Typst perde CSS |
| **Blitz sozinho** | Parse, estilo e layout de HTML (Stylo + Taffy + Parley) | Sem saída PDF | n/a | A metade de layout do fulgur; escrever PDF e paginação seria nosso |
| **Chromium (atual)** | Navegador completo via CDP | Sim (CSS de impressão) | Não entre versões | CSS completo, mas um processo de navegador por worker |

O fulgur é a única stack que já cobre o pipeline que este projeto precisa
(HTML + CSS entrando, PDF paginado saindo) com implementação nativa em Rust. Seus
índices de aprovação no WPT são honestos e baixos nas suítes de paged media
(`css-page` ~24%, `css-multicol` ~5%), então a superfície suportada é um
subconjunto curado, não um navegador.

## Adequação ao projeto

Necessidades dos templates embutidos e dos perfis de PDF:

| Requisito | fulgur hoje | Risco |
| --- | --- | --- |
| Tabelas que quebram entre páginas, cabeçalhos repetidos | Quebra de página existe; verificar com o board pack | Médio |
| Documentos RTL (`meta.direction`) | Blitz/Parley tratam bidi; verificar | Médio |
| Fontes CJK e por locale | Empacotamento e subsetting; fallback de fonte do sistema não é determinístico | Médio |
| Templates de header/footer | Margin boxes GCPM e running elements | Médio |
| PDF/A (1-4), PDF/UA-2, anexos, criptografia AES-256 | Só PDF marcado/PDF/UA-1 mencionado; sem PDF/A, anexos ou criptografia | Alto |
| Selo de assinatura | Independente do backend (anexado após o EOF) | Baixo |
| Estabilidade de saída entre versões | Projeto jovem (v0.41, primeira release em 2026-03) | Alto |

Os perfis de conformidade PDF são a parte difícil: este projeto pós-processa a
saída do Chromium para PDF/A, PDF/UA-2, criptografia e anexos. Com outro
renderizador, o pós-processamento precisaria funcionar sobre a saída dele (o
pós-processamento do `pdf_backend` já é baseado em lopdf, o que ajuda) ou ser
reimplementado.

## Plano do experimento

1. Adicionar o `fulgur` atrás de uma feature opcional e implementar
   `PdfRenderer` para ele (`FulgurRenderer`); sem mudar o padrão.
2. Renderizar os payloads da galeria (board pack, extrato, relatório RTL,
   livro-razão de 300 linhas) com os dois renderizadores e comparar contagem de
   páginas, extração de texto e screenshots.
3. Rodar os validadores de PDF/A e PDF/UA (veraPDF) na saída do fulgur pelo
   pós-processamento existente.
4. Medir cold start, throughput e memória de pico contra o pool do Chromium.
5. Decidir: manter o Chromium como padrão, adotar o fulgur como backend
   alternativo, ou abrir os gaps upstream e revisitar em seis meses.

Critérios de sucesso para adoção: todo documento da galeria renderiza, o
veraPDF aceita os perfis que a referência Python aceita, RTL e CJK ficam certos,
e a saída determinística é idêntica byte a byte entre duas execuções.

## Experimento (implementado)

A feature `fulgur` adiciona `fulgur = { version = "0.41", optional = true }` e
`FulgurRenderer`, que implementa `PdfRenderer`. Ele mapeia tamanho de página,
margens, orientação, bookmarks, tagged/PDF/UA-1 e metadados do documento.
PDF/A, PDF/UA-2, anexos, criptografia, allowed hosts, page ranges, scale,
timeout, artefatos de debug e templates de header/footer falham fechado com erro
explícito, como o shim do WeasyPrint faz.

Os passos restantes do plano (comparação da galeria, veraPDF, throughput) estão
no roadmap. Os dois testes do renderizador passam no Windows: um documento
simples vira um PDF válido em milissegundos, in-process, e as rejeições de
conformidade falham fechado como esperado.

## Resultados do experimento (board pack, Windows)

`cargo run --example fulgur_compare --features fulgur` renderiza
`demo/board_pack.json` com as duas engines e grava quatro PDFs em
`target/fulgur-compare/`:

| Métrica | Chromium | fulgur |
| --- | --- | --- |
| Páginas | 2 | 2 |
| Bytes (simples) | 93.683 | 76.069 |
| Palavras extraídas | 56 | 59 |
| Sobreposição de texto (Jaccard) | 0,77 | |
| veraPDF PDF/UA-1 | **PASS** | **FAIL** |

A saída PDF/UA-1 do fulgur falha exatamente uma regra: ISO 14289-1:2014 §7.1-3
("o conteúdo deve ser marcado como Artifact ou ter tag de conteúdo real"), com
127 checagens falhas em `SESimpleContentItem`. Todo o resto do perfil passa
(105 regras, 3.456 checagens).

## Throughput e memória (board pack, Windows, build debug)

`cargo build --example fulgur_throughput --features fulgur`, depois
`fulgur_throughput <chromium|fulgur> 5` por processo, amostrando o pico do
working set da árvore de processos:

| Métrica | Chromium | fulgur |
| --- | ---: | ---: |
| ms por render (5 renders, pool quente) | 130 | 147 |
| Memória de pico (árvore de processos) | 573 MB | 6 MB |

Duas ressalvas: o exemplo é build debug, então o layout in-process do fulgur
roda sem otimização enquanto o navegador já é otimizado; e o número do Chromium
inclui o pool inteiro e seus processos de navegador. Memória é o número
decisivo - cerca de 95x menos - enquanto a velocidade é comparável, com o
fulgur um pouco mais lento nesta configuração sem otimização.

## Escrever a nossa própria engine?

Os blocos existem no ecossistema Rust, mas cobrem a metade fácil:

| Etapa | Crate(s) | Lacuna para este projeto |
| --- | --- | --- |
| Parse de HTML | `html5ever`, `markup5ever` | nenhuma |
| Parse/match de CSS | `stylo` (Servo) | precisa de uma implementação de DOM (`blitz-dom` ou a nossa) |
| Layout de caixas | `taffy` | fluxo block/inline, tabelas e fragmentação não são trabalho do taffy |
| Shaping de texto | `parley`, `harfrust`, `swash` | quebra de linha com floats e controle de órfãs/viúvas é nosso |
| Paged media | - | quebras, running headers/footers, margin boxes, notas de rodapé: a parte difícil |
| Escrita de PDF | `krilla`, `printpdf`, `pdf-writer` | nada a escrever nós mesmos |
| Embedding de fontes | `skrifa`, `subsetter` | nenhuma |

Em outras palavras, o ecossistema já resolve parse, estilo, layout e
serialização de PDF. A peça que falta é exatamente a que faz o WeasyPrint ser o
WeasyPrint: CSS Paged Media e fragmentação (dividir tabelas, manter títulos com
o conteúdo, repetir cabeçalhos de tabela, contadores de página). O fulgur é o
melhor esforço atual nisso; seus próprios números no WPT (24% de `css-page`)
mostram quanto falta mesmo com um time dedicado.

Esforço estimado para paridade com a saída atual do Chromium: meses de trabalho
para um subconjunto, com o pós-processamento de PDF/A, PDF/UA-2, criptografia e
anexos ainda por cima. A recomendação é adotar ou contribuir com o fulgur em vez
de escrever uma quarta engine, e manter o Chromium como referência até o gap de
conformidade fechar.

## Recomendação

Manter o Chromium como padrão por enquanto. O fulgur é a rota mais promissora
para um backend determinístico e a porta torna a comparação barata; o gap de
conformidade (PDF/A, PDF/UA-2, criptografia, anexos) é o que decide.
