# Modelo de segurança (OWASP ASVS 4.0.3)

Escopo: `isis-report-lib` como **biblioteca** (sem listeners de rede, sem
autenticação, sem sessões, sem gestão de usuários). Contexto de avaliação: uso
embutido - integradores passam payloads JSON/JSONL/CSV/TOON e entregam artefatos
PDF/XLSX/CSV/HTML. Achados marcados **L1** são a barra do Nível 1; notas
**L2/L3** mostram onde o projeto já atende níveis mais altos. É uma
autoavaliação contra o padrão público, não uma certificação. O modelo de ameaças
completo está no [ADR 0006](../adr/0006-security-model.md) e o processo de
comunicação no `SECURITY.md`.

Convenções: **Pass** (controle implementado e testado), **Partial** (atende à
intenção com limites documentados), **N/A** (não existe essa superfície no
projeto).

## V1 - Arquitetura, Desenho e Modelagem de Ameaças

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 1.1.4 | L1L2 | Pass | Fronteiras de confiança, componentes e fluxos: ADR 0006 e `SECURITY.md` |
| 1.1.5 | L1L2 | Pass | Pipeline e pool do Chromium documentados em `pdf_backend`/páginas do livro |
| 1.1.7 | L1L2 | Pass | O ADR 0006 é o checklist de código seguro, aplicado pela CI (clippy `-D warnings`, CodeQL, cargo-deny, fuzz, testes) |
| 1.5.4 | L1L2 | Pass | Codificação de saída no interpretador: MiniJinja renderiza com autoescape HTML (`rendering.rs`) |
| 1.7.1 | L1L2 | Partial | `logging::log_value` codifica campos controlados pelo chamador, mas não há logger central: a aplicação hospedeira cuida do roteamento de logs |
| 1.10.1 | L1L2 | Partial | Todo push/PR roda os gates da CI; a aprovação de revisão é um processo de mantenedor único e a proteção de branch é configuração do repositório, não código |
| 1.11.1 | L1L2 | Pass | Componentes documentados pela função de segurança no ADR 0006 e nos docs do crate |
| 1.14.3 | L1L2 | Partial | `cargo-deny` barra advisories em toda execução da CI; atualizações automáticas de dependência não estão configuradas no repositório |
| V1.2/V1.3/V1.4 (auth/sessão/acesso) | - | N/A | não existem identidades, sessões ou decisões de acesso na biblioteca |
| V1.6 (ciclo de vida de chaves) | - | Partial | Chaves são bytes-de-entrada/nunca-logadas; rotação por `key_id` é suportada (`--key-file` repetível na CLI); armazenamento é dever do deployer |
| V1.8/V1.9 | - | N/A | a biblioteca não classifica dados do chamador nem abre conexões; TLS e armazenamento de segredos são deveres do deployer |

## V5 - Validação, Sanitização e Codificação

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 5.1.3 | L1L2 | Pass | Validação positiva de layout/operadores/máscaras (valores allow-listed, `Error` fail-closed); dados de texto livre são codificados na saída em vez de restringidos |
| 5.1.4 | L1L2 | Partial | O envelope é validado contra chaves/tipos do schema e regras profundas de campo falham fechado incrementalmente; não há validação por derive do serde |
| 5.2.2 | L1L2 | Pass | `DEFAULT_MAX_BYTES`/`DEFAULT_MAX_ROWS` aplicados antes da modelagem para toda saída; `meta.limits` do payload só pode apertar; profundidade de aninhamento limitada |
| 5.2.4 | L1L2 | Pass | Sem execução dinâmica de código: `#![forbid(unsafe_code)]`, sem equivalente a `eval`, templates são MiniJinja orientados a dados |
| 5.2.5 | L1L2 | Pass | MiniJinja com autoescape HTML; templates não executam código nativo |
| 5.2.6 | L1L2 | Pass | A renderização não faz fetch no servidor: recursos externos são bloqueados por padrão no Chromium e rejeitados pelo shim do WeasyPrint |
| 5.2.7 | L1L2 | Pass | SVG é gerado, nunca fornecido pelo usuário: só interpolação numérica/geométrica, cores allow-listed, JavaScript desabilitado na renderização |
| 5.3.1/5.3.2 | L1L2 | Pass | Escape HTML correto por contexto, preservando locales/Unicode (testes `escapes_untrusted_values` e de formatação) |
| 5.3.3 | L1L2 | Pass | Regressões de XSS armazenado: `<script>`/handlers de evento renderizam inertes |
| 5.3.9 | L1L2 | Pass | Path traversal de template bloqueado (`safe_join`, testado); `validate_template_dir` rejeita diretórios inexistentes |
| 5.5.3 | L1L2 | Pass | JSON via `serde_json`; o parser TOON tem guarda de profundidade e falha fechado |
| resto de V5 | - | N/A | sem parâmetros HTTP, redirects, WYSIWYG, SQL, LDAP, shell de SO, XPath ou parsing XML no escopo |

## V6 - Criptografia Armazenada

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 6.2.1 | L1L2 | Pass | `verify_pdf` nunca entra em panic: bytes malformados reportam `valid: false` com motivo; descriptografia e auditoria de fontes falham fechado com senha errada sem ecoá-la |
| 6.2.2 | L2L3 | Pass | HMAC-SHA256 (`hmac`/`sha2`), Ed25519 (`ed25519-dalek`) e criptografia AES-256 de PDF (`lopdf`); sem criptografia própria |
| 6.2.3/6.2.4/6.2.6 | L1L2 | Pass | Criptografia AES-256 (R6) de PDF; a cifra é fixada pela ISO 32000 |
| 6.2.5 | - | N/A | nenhuma cifra ou modo fraco é oferecido |
| 6.2.7 | L2 | Pass | O envelope (hash + metadados incluindo `key_id`) é assinado; adulteração quebra a verificação |
| 6.2.8 | L2 | Pass | Comparação HMAC em tempo constante (`subtle`); verificação Ed25519 é tempo constante por construção |
| 6.3.1 | L1L2 | Pass | Chaves de `getrandom`; keygen/sign exigem >= 32 bytes; verificação aceita chaves curtas legadas com aviso |
| 6.4.1/6.4.2 | L2L3 | Partial | A biblioteca nunca persiste nem loga chaves ou senhas de PDF e suporta rotação; armazenamento em vault/HSM fica com o deployer |
| V6.1.x | - | N/A | criptografia de PDF é proteção opcional da saída, não armazenamento de PII em repouso |

## V7 - Tratamento de Erros e Logs

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 7.1.1/7.1.2 | L1L2 | Pass | Segredos e corpos de payload nunca são logados; mensagens de erro nomeiam campos e formas, nunca valores (ADR 0006) |
| 7.3.1 | L1L2 | Pass | `logging::log_value` escapa CR/LF/tabs, caracteres ANSI/controle e separadores Unicode, com tamanho limitado; a instalação do logger é da aplicação |
| 7.4.1 | L1L2 | Pass | A verificação de assinatura devolve um veredito genérico; a CLI sai `0/1/2` sem internos |
| 7.4.2 | L1L2 | Pass | Erros fail-closed em entradas, layout, exportação, assinatura e backends de PDF |
| resto de V7 | - | N/A | sem decisões de autenticação ou pipeline centralizado de logs na biblioteca |

## V10 - Código Malicioso

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 10.1.1 | L3 | Pass | CodeQL para Rust, `cargo-deny`, clippy `-D warnings`, alvos de fuzz e a suíte de testes rodam na CI |
| 10.2.3 | L3 | Partial | Sem segredos embutidos (chaves são geradas em runtime); nenhum scanner dedicado de segredos está configurado |
| 10.3.2 | L1L2L3 | Pass | Sem auto-update ou execução remota de código: JavaScript desabilitado, sem fetch de links, sem imports dinâmicos |

## V12 - Arquivos e Recursos

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 12.1.1 | L1L2 | Pass | Caps de quota do operador aplicados fail-closed para toda saída; limites do payload só podem apertá-los; guardas de recursão limitam o aninhamento |
| 12.3.1/12.3.2/12.3.5 | L1L2 | Pass | Nomes de template não escapam do diretório de templates (testado); metadados do usuário nunca tocam APIs de filesystem |
| 12.3.3 | L1L2 | Pass | Sem inclusão remota de arquivos: recursos externos bloqueados, links removidos |
| 12.3.6 | L1L2 | Pass | Sem bibliotecas remotas na saída; JavaScript desabilitado |
| 12.6.1 | L1L2L3 | Pass | HTTP(s) de saída do Chromium é deny-by-default com guarda por página; `allowed_hosts` vem da API/CLI, nunca do payload |

## V13 - API e Serviço Web

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 13.2.2 | L1L2 | Pass | `payload_schema()` é publicado e o envelope é validado fail-closed em todo ponto de entrada |
| resto de V13 | - | N/A | sem API HTTP, sessões, cookies, CORS, GraphQL ou XML na biblioteca |

## V14 - Configuração

| Req | Nível | Veredito | Evidência |
| --- | --- | --- | --- |
| 14.1.3 | L2L3 | Partial | JavaScript desligado, flags mínimas de navegador, sandbox headless conforme a orientação do framework; hardening do host/servidor é dever do deployer |
| 14.2.1 | L1L2 | Pass | `cargo-deny` roda em todo build da CI |
| 14.2.4 | L2L3 | Partial | Dependências vêm do crates.io e são barradas pelo cargo-deny; as GitHub Actions usam tags maiores (`@v4`) em vez de SHA |
| 14.2.5 | L2L3 | Partial | SBOM CycloneDX anexado às releases do GitHub; nenhuma atestação Sigstore é publicada |
| 14.3.2 | L1L2 | Pass | Sem modo debug, erros verbosos ou tracebacks nas saídas |
| resto de V14 | - | N/A | sem cabeçalhos HTTP, CORS ou superfície de servidor na biblioteca |

## Lacunas aceitas (deliberadas, acompanhadas)

1. A gestão de segredos (armazenamento em vault/HSM) fica com o deployer; a
   rotação entre chaves é suportada pela biblioteca, que garante nunca-logar e
   nunca-persistir.
2. A verificação aceita chaves HMAC legadas com menos de 32 bytes para selos
   existentes (com aviso); chaves novas têm >= 32 bytes.
3. Atualização de dependências e proteção de branch são configurações do
   repositório, não código: o cargo-deny barra advisories, mas Dependabot e
   revisões obrigatórias não estão configurados no repositório.
4. As Actions usam tags maiores; fixar por SHA endureceria a cadeia de
   suprimentos e está registrado como acompanhamento.
