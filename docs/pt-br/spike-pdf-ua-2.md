# Spike: PDF/UA-2 (ISO 14289-2:2024)

## Pergunta

O pipeline atual de PDF/UA-1 pode ser elevado a PDF/UA-2, e quanto trabalho
seria?

## Abordagem atual

O Chromium renderiza PDF marcado (cabeçalho PDF 1.4-1.7, árvore de estrutura
padrão). O crate então pós-processa com `lopdf`:

- adiciona `/Lang`, `/MarkInfo`, `/ViewerPreferences` e metadados XMP;
- escreve `pdfuaid:part=1` (e o schema de extensão `pdfuaid` quando combinado
  com PDF/A);
- envolve conteúdo de página sem tag como artefatos;
- dá descrições `/Contents` reais às anotações de link.

O PDF/UA-2 mira PDF 2.0. Reusa o modelo de estrutura do PDF 2.0, exige o
namespace PDF 2.0 no elemento raiz de estrutura e permite combinações que o
PDF/UA-1 proíbe (por exemplo com PDF/A-4).

## Método

1. Gerar um relatório PDF/UA-1 com a CLI atual:
   `isis-report generate payload.json --pdf-ua -o ua1.pdf`.
2. Validá-lo contra o perfil `ua2` com o veraPDF (Docker):
   `docker run --rm -v "$PWD:/data" verapdf/cli --flavour ua2 --format xml /data/ua1.pdf`.

Isso mede os gaps da saída existente, não de uma reescrita hipotética.

## Achados

O relatório simples falha **6 regras** no `ua2`:

| Norma | Regra | Achado | Esforço |
| --- | --- | --- | --- |
| ISO 14289-2 §5 | `pdfuaid:part` deve ser 2 | Escrevemos `1` | Fácil: escrever `2` quando UA-2 for pedido |
| ISO 14289-2 §5 | `pdfuaid:rev` deve ser 2024 | Não escrevemos `pdfuaid:rev` | Fácil: adicionar `rev=2024` |
| ISO 14289-2 §6.1 | Versão do arquivo deve ser 2.0 | O Chromium emite cabeçalho 1.x | Fácil: cabeçalho/catálogo `/Version` para 2.0 |
| ISO 14289-2 §8.2.5.2 | Filho da raiz `StructTreeRoot` deve ser `Document` no namespace `http://iso.org/pdf2/ssn` | Temos um filho `Document` mas sem namespace | Médio: adicionar `/Namespaces` e o namespace no elemento raiz |
| ISO 14289-2 §8.8 | Destinos internos devem ser structure destinations | O outline usa destinos de página | Médio: converter destinos do outline e dos links para `/SD` |
| ISO 32005 Tabela 5 | `Document` não deve conter content items | A árvore é `Document -> NonStruct -> ...`; o wrapper precisa ser reestruturado | Médio: exige uma passada dedicada na árvore |

Notas da inspeção:

- `StructTreeRoot/K` já contém exatamente um elemento `Document`, então o
  requisito do elemento raiz está mais perto do que parecia.
- Todo elemento de estrutura é objeto indireto; o conteúdo está aninhado sob um
  único wrapper `NonStruct`. Esse wrapper é a provável causa do achado do
  ISO 32005 e precisaria ser achatado ou retipado.
- O cabeçalho é `%PDF-1.4` até na saída PDF/UA-1 de hoje, então a mudança de
  versão é pós-processamento, não um recurso do Chromium.

## Avaliação

As mudanças mecânicas de metadados (part, rev, version) são pequenas. O trabalho
real é o reparo da árvore de estrutura e os structure destinations, além de
validar contra um corpus de relatórios complexos (tabelas com cabeçalhos, links
de TOC, figuras, notas, RTL). Um único relatório simples passando não é prova de
que um board pack de 50 páginas passa.

Esforço estimado: **2 a 4 dias focados** para uma implementação opt-in com o
veraPDF `ua2` como teste ignorado, e mais se a marcação do Chromium precisar de
re-parenting manual para tabelas e listas.

## Riscos

- O Chromium emite construções PDF 1.x. Só mudar o cabeçalho para 2.0 pode
  expor regras de conformidade PDF 2.0 que o corpo não satisfaz.
- Structure destinations exigem IDs estáveis de elementos de estrutura para
  cada alvo de outline e anotação de link.
- PDF/UA-2 combinado com PDF/A-4 passa a ser possível, mas só depois de ambos
  estarem estáveis; a combinação não deve ser anunciada antes de validar.
- O veraPDF é o único oráculo; a versão do perfil `ua2` deve ser fixada na
  documentação.

## Recomendação

Implementado depois do spike (`PdfProfile::with_pdf_ua2`, CLI `--pdf-ua-2`). Os
seis gaps foram resolvidos elevando o cabeçalho para 2.0, escrevendo
`pdfuaid:part=2` e `rev=2024`, declarando o namespace de estrutura PDF 2.0,
achatando os wrappers `NonStruct`, reparando o conteúdo de tabelas e preenchendo
linhas, e convertendo destinos de outline/link em structure destinations. O
veraPDF `ua2` aceita tanto o relatório simples quanto o board pack, e
PDF/A-4e + PDF/UA-2 passa nos dois perfis.

Manter PDF/UA-1 como padrão até o corpus de documentos complexos de clientes ser
validado.

## Validação de corpus

Depois da primeira implementação, cinco documentos foram validados contra o
veraPDF `ua2`: o board pack, uma variante RTL (`he-IL`), um livro-razão de 300
linhas e várias páginas, um relatório de mídia (logo, seção de imagem e marca
d'água) e um relatório com notas e regras de célula. Dois gaps apareceram e
foram corrigidos:

- conteúdo de item de lista estava envolto em `Span`; PDF/UA-2 exige `LBody`
  sob `LI`;
- um `Figure` contêiner vindo da marca d'água/imagem aninhada não tinha `/Alt`.

Os cinco passam agora. A checagem está no teste ignorado
`verapdf_accepts_pdf_ua2_complex_corpus`, executável via `verapdf_docker`.

Uma segunda passada de endurecimento adicionou um corpus de borda validado
contra o veraPDF `ua2`: tabelas com células mescladas (`ColSpan`/`RowSpan`) e
cabeçalhos com spanner, listas aninhadas e parágrafos dentro de itens, legendas
de figura e links internos. Ele revelou e corrigiu mais quatro gaps:

- qualquer filho de item de lista que não seja `Lbl`/`LBody` (`P`, `L`, `Link`,
  ...) é agrupado em um único `LBody`;
- o preenchimento de linhas de tabela considera a ocupação da grade por
  `ColSpan` e `RowSpan`;
- um `Caption` no meio da tabela é movido para o primeiro filho;
- structure destinations usam o `ParentTree` da página e as matrizes
  gráfica/texto do content stream para apontar para o título ou bloco real na
  página, convertem ações `GoTo` do outline e preferem o `/SE` do item de
  outline.

O corpus de borda está no teste `verapdf_accepts_pdf_ua2_edge_corpus`, e
`pdf_ua2_generated_destinations_target_structure` verifica que links do sumário
e outlines apontam para elementos de título em vez de cair no `Figure` do logo.

## Critérios de aceite para uma implementação futura

- [ ] Um relatório simples e um board pack passam no veraPDF `ua2`.
- [ ] A saída PDF/UA-1 fica inalterada quando UA-2 não é pedido.
- [ ] Links do TOC e entradas de outline usam structure destinations.
- [ ] O XMP declara `pdfuaid:part=2` e `pdfuaid:rev=2024`.
- [ ] O cabeçalho ou catálogo do PDF declara versão 2.0.
- [ ] A feature está documentada com suas limitações e a versão do veraPDF.
