# Plano 0.9.0: criptografia AES-256 e permissões

## Objetivo

Adicionar criptografia AES-256 opcional com senhas de usuário/proprietário e permissões de documento para PDFs regulares, sem mudar a saída existente quando a criptografia não é pedida.

## Status

- [x] M1 modelo de criptografia e permissões com redação de senhas.
- [x] M2 pós-processamento AES-256 V5/R6 e bits de permissão.
- [x] M3 senhas por ambiente e listas de permissão na CLI.
- [x] M4 testes, docs e release `0.9.0`.

## Decisões

- A criptografia usa o security handler AES-256 do PDF 2.0 (`V 5`, `R 6`) via
  `EncryptionVersion::V5`/`Aes256CryptFilter` do lopdf.
- `PdfEncryption::new(user_password, owner_password)` libera todas as permissões
  por padrão. Senha de usuário vazia é permitida para permissões só de
  proprietário; as duas vazias são rejeitadas.
- `PdfPermissions` padrão é `all()`; `none()` mais builders `with_*` cria
  conjuntos restritos. Cópia para acessibilidade continua habilitada
  independentemente da permissão de cópia.
- Metadados XMP são criptografados por padrão; `with_encrypt_metadata(false)`
  os deixa legíveis.
- Saídas PDF/A e PDF/UA rejeitam criptografia: PDF/A proíbe criptografia e a
  saída PDF/UA-1 criptografada não é validada nesta release.
- Senhas são redigidas no `Debug`; `PdfProfile` não serializa configurações de
  criptografia.
- A CLI nunca aceita senhas como flags. Lê de variáveis de ambiente indicadas por
  `--user-password-env`/`--owner-password-env` para evitar histórico de shell e
  listagens de processos.
- A lista de permissões da CLI aceita `all`, `none`, `print`,
  `high-quality-print`, `modify`, `copy`, `annotate`, `fill-forms` e `assemble`.

## Esboço de API

```rust
pub struct PdfPermissions {
    pub print: bool,
    pub print_high_quality: bool,
    pub modify: bool,
    pub copy: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub assemble: bool,
}

pub struct PdfEncryption {
    pub user_password: String,
    pub owner_password: String,
    pub permissions: PdfPermissions,
    pub encrypt_metadata: bool,
}

impl PdfProfile {
    pub fn with_encryption(self, encryption: PdfEncryption) -> Self;
    pub fn without_encryption(self) -> Self;
}
```

## No escopo

- Criptografia AES-256 V5/R6 com senhas de usuário/proprietário.
- Bits de permissão para impressão, impressão de alta qualidade, modificação,
  cópia, anotação, formulários e montagem.
- Senhas por ambiente na CLI, `--permissions` e `--no-encrypt-metadata`.
- Validação fail-closed: senhas vazias, senhas >127 bytes, bytes NUL e
  conflitos de conformidade.
- Testes unitários, e2e e ignorados com Chromium para saída criptografada.
- Atualizações de README, guia de migração, roadmap e changelog.

## Fora do escopo

- Criptografia legada RC4/AES-128.
- Ler ou descriptografar PDFs criptografados arbitrários.
- Criptografia combinada com PDF/A ou PDF/UA-1.
- Criptografia por certificado e DRM.

## Critérios de aceite

- [x] PDFs criptografados abrem com as senhas de usuário e proprietário e
      rejeitam senha errada.
- [x] Os bits de permissão são escritos e as restrições de cópia/modificação são
      preservadas.
- [x] Senhas vazias, grandes demais e com NUL falham fechado.
- [x] PDF/A e PDF/UA rejeitam criptografia.
- [x] A CLI lê senhas apenas de variáveis de ambiente.
- [x] `--permissions` aceita a lista documentada e rejeita nomes desconhecidos.
- [x] Cobertura acima de 90% e `pdf_backend` acima de 90%
      (92,47% total, `pdf_backend` 92,09%).
- [x] `0.9.0` publicada via Trusted Publishing com o SBOM.
