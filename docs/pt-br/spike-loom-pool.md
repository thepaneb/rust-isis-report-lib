# Spike: model checking do pool de PDF com loom

Status: avaliado, não adotado. A lógica de coordenação é coberta por testes
unitários com workers falsos.

## O que o pool faz

- Um `LazyLock<Mutex<Option<Arc<PdfPool>>>>` por processo, criado sob demanda,
  invalidado quando uma requisição cai e tomado no shutdown.
- Um canal ilimitado e um contador atômico de in-flight por worker.
- `pick` envia o trabalho ao worker menos ocupado; `pool_render` tenta de novo
  uma vez, invalidando o pool quando o worker sumiu.
- Uma thread de SO por worker rodando um runtime Tokio que lança o Chromium,
  escreve diretórios de perfil em disco e espera por timers.

## O que o loom exigiria

Toda primitiva de sincronização no caminho teria que ser a do loom
(`loom::sync::{Arc, Mutex}`, `loom::thread`, `loom::sync::atomic`) atrás de
`#[cfg(loom)]`, com um harness `loom::model(|| ...)`. O canal do Tokio, o
runtime, o navegador e o filesystem não têm equivalentes no loom, então teriam
que ser abstraídos atrás de traits e substituídos por fakes.

## Por que não vale a pena hoje

- O modelo exercitaria os fakes, não o worker real: o ciclo de vida do
  Chromium, os timeouts de ociosidade e a limpeza de perfis são onde as corridas
  de verdade vivem.
- O loom explora todas as intercalações: um pool de quatro workers com retries,
  lock global e canais por worker explode rapidamente mesmo com limites
  pequenos.
- O encanamento de dependência e `cfg(loom)` tocaria código de produção para
  ganhar pouco sobre a cobertura e2e existente.

## O que fazemos no lugar

- Testes unitários da lógica de coordenação com workers falsos: balanceamento
  do `pick`, sinalização de shutdown e drop, contabilidade de in-flight
  (`pdf_backend::pool`).
- O ciclo de vida do navegador continua coberto pelos testes e2e de PDF
  ignorados e pela CI nas três plataformas, incluindo os casos de reuso e
  recuperação do pool.

## Revisitar se

O pool ganhar uma costura que torne os workers substituíveis sem tocar código de
produção (por exemplo, depois da separação `PdfRenderer`/pool), ou se a
concorrência crescer (pool assíncrono, cancellation tokens).
