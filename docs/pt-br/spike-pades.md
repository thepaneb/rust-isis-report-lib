# Spike: assinaturas PAdES com carimbo de tempo

Status: implementado através do crate `underskrift`; a parte de desenho abaixo
é o registro histórico da decisão.

## Onde estamos

`sign_pdf` anexa um envelope `%ISIS-SIGNATURE` depois do `%%EOF` (HMAC-SHA256
ou Ed25519). É um selo de origem à prova de adulteração, não uma assinatura
digital de PDF: leitores o ignoram e ele não aparece no painel de assinaturas.
PAdES é o padrão para assinaturas reais de PDF.

## O que o PAdES exige

- Um campo de assinatura (`/Sig`, `/FT /Sig`, dicionário `/V`) adicionado com
  **atualização incremental**, para os bytes originais ficarem intactos.
- Um `/ByteRange` cobrindo o arquivo inteiro exceto o placeholder `/Contents`,
  que guarda o CMS `SignedData` codificado em DER (detached, com o certificado
  do assinante).
- Perfis baseline PAdES (ETSI EN 319 142): **B-B** (assinatura CMS), **B-T**
  (mais um token de timestamp RFC 3161 de uma TSA), **B-LT** (dados de
  validação em um DSS) e **B-LTA** (timestamp de arquivamento).

## Ecossistema (verificado em dezembro de 2026)

| Necessidade | Crate | Estado |
| --- | --- | --- |
| Assinatura de PDF | nenhuma | `signpdf` não existe no crates.io; `pades` 0.1 é **leitor/validador**, não assinante |
| CMS SignedData | `cms` 0.2 | bloco RustCrypto, sem builder de alto nível |
| Certificados | `x509-cert` 0.3 | parse/build |
| Chaves | `rsa` 0.10, `p256` 0.14, `ed25519-dalek` 3 | assinar/verificar |
| Edições de PDF | `lopdf` 0.47 | suporta atualizações incrementais |
| Certificados de teste | `rcgen` (dev-dependency) | certificados autoassinados |

Não existe assinante pronto, então o B-B significaria montar a estrutura CMS a
partir das primitivas do RustCrypto.

## Desenho proposto

- Feature `pades = ["pdf", "dep:cms", "dep:x509-cert", "dep:der", "dep:rsa"]`
  mais um backend de chave por algoritmo.
- Esboço de API:

  ```rust
  let signer = PadesSigner::from_pem(certificate_pem, key_pem)?;
  let signed = sign_pdf_pades(&pdf, &signer, None)?;              // B-B
  let stamped = sign_pdf_pades(&pdf, &signer, Some(&tsa))?;       // B-T
  ```

- `TimestampAuthority` é um **trait**: a aplicação é dona do cliente HTTP, das
  credenciais e da URL da TSA, coerente com o modelo sem rede do crate.
- Assinatura em duas passadas: reservar um `/Contents` de tamanho fixo (por
  exemplo 32 KiB), calcular o `/ByteRange`, assinar e então gravar os bytes no
  placeholder.

## Plano de testes

- Gerar um certificado autoassinado com `rcgen` em um teste de fixture.
- Verificar a saída de forma independente: `openssl cms -verify` (B-B) e
  `openssl ts -verify` com uma resposta de timestamp local (B-T), além do crate
  `pades` como leitor de terceiros.
- O veraPDF valida PDF/A, não assinaturas; mantê-lo para a combinação de
  arquivamento (PAdES + PDF/A é um par comum).
- Adobe Reader e DocuSign não rodam na CI; documentar verificações manuais.

## Riscos

- Acertar a atualização incremental e os byte ranges é a parte difícil; um
  range errado invalida a assinatura em silêncio.
- A construção DER e a cadeia de certificados são sujeitas a erro sem um crate
  CMS de alto nível.
- O carimbo de tempo precisa de uma TSA em runtime, então não pode ser padrão.
- Validação de longo prazo (DSS, OCSP/CRL) é outro perfil em cima.

## Recomendação

Começar pelo **B-B** (sem TSA) com fixture autoassinada e depois adicionar
**B-T** pelo trait `TimestampAuthority`. Manter o selo existente para os casos
que só precisam de integridade.

## Implementado

A feature `pades` envolve o crate [`underskrift`](https://crates.io/crates/underskrift)
(BSD-2-Clause, MSRV 1.75) em vez de montar o CMS à mão:

```rust
let signed = sign_pdf_pades(&pdf, &pkcs12_bytes, "password")?;
```

`sign_pdf_pades` carrega uma identidade PKCS#12 e `sign_pdf_pades_with_key`
recebe uma chave RSA em DER mais a cadeia de certificados; ambos produzem uma
assinatura PAdES B-B com o subfiltro ETSI.CAdES.detached. O parser de PKCS#12
só entende a criptografia clássica, então material DER é o caminho portável. Os
testes assinam um PDF da galeria com uma identidade autoassinada sintética
(`tests/fixtures/pades-key.der` e `pades-cert.der`) e conferem que os bytes
originais são preservados e o dicionário de assinatura é anexado.

O B-T (timestamp na assinatura) é `sign_pdf_pades_with_timestamp`, atrás da
feature `pades-timestamp`. O `underskrift` 0.1 só cria a assinatura B-B e ignora
as próprias opções `pades_level`/`tsa_url`; por isso o wrapper calcula o
message imprint RFC 3161 sobre o valor da assinatura do CMS, pede o token com o
cliente TSA do `underskrift` e o embute no atributo não assinado
`signatureTimeStampToken` (1.2.840.113549.1.9.16.2.14), mantendo o `/ByteRange`
inalterado e preenchendo com zeros o placeholder de 16 KiB de `/Contents`.
Chaves ou URLs de TSA inválidas falham fechado com erros de assinatura tipados.
Os testes cobrem a assinatura B-B com identidades DER e PKCS#12, a reescrita do
CMS com um token sintético, e a requisição a uma TSA real fica ignorada a menos
que `TSA_URL` esteja definido.
