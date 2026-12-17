# ADR 0006: Modelo de segurança

- Status: aceito
- Data: 2026-12-02

## Contexto

Payloads de relatório, templates, dados de imagem e PDFs assinados são entradas
não confiáveis. A referência em Python já falha fechado em chaves de envelope
desconhecidas, limita quotas, protege contra fórmulas de planilha e oculta
mensagens de erro. A porta Rust deve fazer o mesmo sem vazar valores de payload
em logs ou erros.

## Decisão

- Validar o envelope do payload antes da modelagem: chaves desconhecidas no
  topo/meta e valores com tipo errado falham fechado; mensagens de erro nomeiam
  campos e formas, nunca valores do payload.
- Aplicar quotas do operador e do payload em linhas, bytes e registros aninhados;
  limites do payload só podem apertar os do operador.
- Escapar todos os valores de template; permitir markup cru apenas para SVG
  pré-construído e fontes de imagem data-URI validadas. Bloquear introspecção
  Jinja e construções inseguras.
- Aceitar imagens só como `data:image/{png,jpeg,gif,webp};base64,...` com
  checagem de magic bytes, tamanho e base64; rejeitar URLs externas/de arquivo na
  renderização.
- Proteger células CSV e XLSX contra injeção de fórmula mantendo negativos
  numéricos como números.
- Redigir campos controlados pelo chamador com `logging::log_value` (linha única,
  caracteres de controle escapados, tamanho limitado).
- Assinar PDFs com HMAC-SHA256 ou Ed25519; a verificação nunca entra em panic com
  bytes malformados e reporta inválido em vez de lançar.
- Manter acesso de rede do PDF deny-by-default com allowlist explícita de hosts
  e bloquear WebSockets/service workers.

## Consequências

- Payloads malformados ou hostis falham antes de templates, exportadores ou o
  Chromium os verem.
- Usuários podem confiar em erros/logs para diagnóstico sem expor dados do
  payload.
- A postura de segurança é coberta por testes de regressão e advisories do
  cargo-deny.
