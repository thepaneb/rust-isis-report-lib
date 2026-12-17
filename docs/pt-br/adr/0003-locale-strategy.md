# ADR 0003: Estratégia de locale (ICU4X + símbolos compatíveis com Babel)

- Status: aceito
- Data: 2026-12-02

## Contexto

A biblioteca Python formata números e datas com Babel/CLDR. O Rust não tem
equivalente ao Babel; o ICU4X fornece os dados CLDR, mas algumas escolhas
(símbolos de moeda, agrupamento, tamanhos de data, marcas RTL) podem diferir. O
projeto promete paridade exata para `pt-BR` e `en-US`, com diferenças
documentadas nos demais.

## Decisão

- Usar ICU4X com dados compilados para formatação decimal e de datas.
- Forçar o sistema de numeração latino (`-u-nu-latn`), porque o Babel também
  renderiza dígitos latinos para `ar-EG` e `he-IL`.
- Manter uma tabela de moedas pequena e explícita, compatível com o Babel, para
  `pt-BR`/`en-US` (incluindo fallbacks de código ISO como `EGP`, `RUB`, `CNY`,
  `AUD`, `JPY`).
- Adicionar wrappers RTL e marcas finais em árabe onde o Babel faz, e usar os
  mesmos símbolos nas máscaras nativas de XLSX.
- Aplicar um shim de agrupamento de 4 dígitos compatível com o Babel em
  `pt-PT`/`es-ES`, onde o `minimumGroupingDigits=2` do CLDR deixaria `1 234,50`
  sem agrupamento no ICU4X.
- Normalizar locales com hífen/underscore (`pt-BR` == `pt_BR`) e falhar fechado
  em locales desconhecidos.
- Cobrir `pt-BR`, `en-US`, `pt-PT`, `de-DE`, `fr-FR`, `es-ES`, `ja-JP`, `ar-EG`,
  `he-IL`, `ru-RU`, `zh-CN`, `hi-IN` e `en-GB` na matriz de locales.

## Consequências

- Os fixtures de `pt-BR`/`en-US` são exatos para HTML, CSV, texto e máscaras
  XLSX.
- A matriz de 20 locales bate com o Babel para números, moeda, percentual e
  datas médias, incluindo agrupamento de 4 dígitos e posição da moeda por
  locale.
- Outros locales continuam utilizáveis via CLDR, sem fingir ser idênticos byte a
  byte ao Babel.
- Correções de moeda/data/agrupamento ficam localizadas em um módulo em vez de
  vazar para templates ou exportadores.
