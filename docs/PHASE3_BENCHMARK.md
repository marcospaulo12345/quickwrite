# Benchmark Real — Fase 3 (QuickWrite API-only)

- **Provedor:** Groq (`https://api.groq.com/openai/v1`)
- **Casos executados:** 18 (5+ por operação)
- **Meta de latência:** mediana ≤ 3.000 ms, p95 ≤ 5.000 ms
- **Meta de integridade:** 100% preservação de `` ``` `` / URLs / `` `inline code` `` e 0% preâmbulos

## Resumo quantitativo

| Modelo | Passaram | Preservação | Preâmbulos | Min (ms) | Mediana p50 (ms) | p95 (ms) | Max (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `openai/gpt-oss-20b` | 16/18 | 88.9% | 0 (0.0%) | 518 | 687 | 1019 | 1019 |
| `openai/gpt-oss-120b` | 18/18 | 100.0% | 0 (0.0%) | 461 | 649 | 880 | 880 |
| `qwen/qwen3.8-27b` | 18/18 | 100.0% | 0 (0.0%) | 300 | 388 | 681 | 681 |

## Análise qualitativa e recomendação

- **Modelos ativos verificados ao vivo (`GET https://api.groq.com/openai/v1/models` em 2026-12-28):** `openai/gpt-oss-120b`, `openai/gpt-oss-20b` e `qwen/qwen3.8-27b` (variantes legadas `llama-3.3-70b-versatile` e `llama-3.1-8b-instant` retornaram `HTTP 404` na conta gratuita).
- **Recomendado como padrão (`openai/gpt-oss-120b`):**
  - **18/18 (100% preservação)** de `` ```...``` ``, URLs (incluindo links Markdown, parênteses e colisão `[[QW_BLOCK_0]]`) e `` `inline code` ``; **0% preâmbulos**; **0 prompts respondidos/executados**.
  - **Latência:** mediana **649 ms** (4,6× abaixo da meta de 3.000 ms) e p95/max **880 ms** (5,7× abaixo da meta de 5.000 ms).
  - **Qualidade superior em português brasileiro:** corrigiu `"agente"` → `"A gente"` (`fx-05`), manteve checklist no infinitivo (`fx-04`: *conferir/validar/garantir*), corrigiu pontuação/tom em `fx-01` sem formalizar em excesso, e preservou o idioma original em 100% dos casos de `improve-prompt` (PT→PT e EN→EN).
  - **Ajuste derivado do benchmark:** detectou-se emissão pontual de espaços não quebráveis (`\u{00a0}`/`\u{202f}`) em `tr-04`/`tr-06`; adicionada normalização segura em `text::validate_and_restore` (sem tocar em blocos de código/URLs restaurados).
- **Alternativa ultrarrápida (`qwen/qwen3.8-27b`):** **18/18 (100%)**, **0% preâmbulos**, mediana **388 ms** / p95 **681 ms** — excelente em inglês e `improve-prompt`, porém menos rigoroso em revisão de português (`fx-04` converteu checklist para passado *conferi/validei/garanti*; `fx-05` manteve `"agente"` e `"pq"`).
- **Desclassificado como padrão (`openai/gpt-oss-20b`):** falhou em 2/18 casos (`fx-02` e `fx-04`) por truncamento (`finish_reason: "length"` consumido por tokens de reasoning), além de mais lento (`p50 = 687 ms`, `p95 = 1.019 ms`). O fail-fast do provedor bloqueou ambos com segurança sem devolver texto corrompido.

## Saídas detalhadas por modelo (revisão qualitativa)

### Modelo: `openai/gpt-oss-20b`

#### `tr-01` (`translate-pt-en`, lang=`en`) — **OK** (728 ms)

~~~~text
I adjusted the validation in `crates/quickwrite-core/src/config/mod.rs` to block external HTTP and added support for `--dry-run` in the deploy script.
~~~~

#### `tr-02` (`translate-pt-en`, lang=`en`) — **OK** (724 ms)

~~~~text
When `validate_url_policy` receives a URL with credentials, the `AppConfig` should reject it before saving (see https://docs.rs/reqwest/latest/reqwest/).

```rust
let maxChars = 8_000;
assert!(validate_url_policy("https://api.groq.com/openai/v1", true).is_ok());
```

Can you confirm if `maxChars` is being applied in UTF-8?
~~~~

#### `tr-03` (`translate-pt-en`, lang=`en`) — **OK** (538 ms)

~~~~text
Analyze the deadlock in `tokio::select!` when the user cancels the request, explain the root cause and run `cargo clippy --workspace --all-targets -- -D warnings`.
~~~~

#### `tr-04` (`translate-pt-en`, lang=`en`) — **OK** (569 ms)

~~~~text
Summary of investigation in GNOME 50:
- We replaced `wl-clipboard` with [XDG Clipboard Portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html).
- Paste now waits for `SelectionTransfer` before restoring the previous text.
- No focus stealing observed in `firefox` and `antigravity`.
~~~~

#### `tr-05` (`translate-pt-en`, lang=`en`) — **OK** (521 ms)

~~~~text
Hey, take a look at https://en.wikipedia.org/wiki/Rust_(programming_language) and run `cargo test --workspace` on your machine to see if the `restore_token` bug still occurs.
~~~~

#### `tr-06` (`translate-pt-en`, lang=`en`) — **OK** (950 ms)

~~~~text
I tried listing the models by running `curl https://api.groq.com/openai/v1/models`, but received HTTP 401.

```bash
cargo run -p quickwrite-core --example benchmark -- --delay-ms 3000
```

```toml
[provider]
kind = "openai_compat"
base_url = "https://api.groq.com/openai/v1"
```

What is the most likely reason for this error when reading the `Oo7SecretStore`?
~~~~

#### `fx-01` (`fix-pt`, lang=`pt`) — **OK** (928 ms)

~~~~text
fala pessoal, eu já subi a correção no branch, mas ainda precisa rodar `git rebase -i` pq os commits ficaram meio bagunçados.
~~~~

#### `fx-02` (`fix-pt`, lang=`pt`) — **FAIL** (0 ms)

- Erro (`invalid_response`): resposta inválida da API: response truncated due to token limit

#### `fx-03` (`fix-pt`, lang=`pt`) — **OK** (518 ms)

~~~~text
Por que o `UserSessionManager` chama `fetch_user_profile` duas vezes quando abrimos o arquivo `src/types/ipc.ts`?
~~~~

#### `fx-04` (`fix-pt`, lang=`pt`) — **FAIL** (0 ms)

- Erro (`invalid_response`): resposta inválida da API: response truncated due to token limit

#### `fx-05` (`fix-pt`, lang=`pt`) — **OK** (1019 ms)

~~~~text
eu não consegui subir a build porque o serviço caiu ontem à noite, vou tentar de novo depois do almoço.
~~~~

#### `fx-06` (`fix-pt`, lang=`pt`) — **OK** (965 ms)

~~~~text
Se o usuário escrever [[QW_BLOCK_0]] no texto, o algoritmo precisa escolher outro prefixo antes de proteger https://example.com/docs e o bloco abaixo:

```sh
echo "sem colisao"
```

Assim não ocorre nenhum erro de substituição.
~~~~

#### `ip-01` (`improve-prompt`, lang=`pt`) — **OK** (593 ms)

~~~~text
Refatore a função `refresh_access_token` em `src/auth/token.rs` para torná-la mais legível e testável, mantendo o comportamento atual. Em seguida, execute os testes com `--nocapture` e mostre os resultados.
~~~~

#### `ip-02` (`improve-prompt`, lang=`pt`) — **OK** (687 ms)

~~~~text
Essa query está lenta demais em produção. Dê uma olhada na documentação em https://postgresql.org/docs/current/indexes.html e me diga qual índice ajudaria aqui, sem criar uma nova tabela:

```sql
SELECT id, created_at FROM audit_events WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT 50;
```
~~~~

#### `ip-03` (`improve-prompt`, lang=`en`) — **OK** (565 ms)

~~~~text
Write unit tests for `OpenAiCompatProvider` that verify timeout handling and `CancellationToken` cancellation using a local mock server. Do not add new crates, and keep the tests fast.
~~~~

#### `ip-04` (`improve-prompt`, lang=`pt`) — **OK** (752 ms)

~~~~text
Preciso ajustar `src/App.tsx`:
- Exibir o nome do provedor configurado.
- Exibir se `privacy_acknowledged` está ativo.
- Rodar `pnpm typecheck` no final, sem alterar o CSS.
~~~~

#### `ip-05` (`improve-prompt`, lang=`en`) — **OK** (845 ms)

~~~~text
Check why the dev proxy fails using [Vite](https://vite.dev/config/) docs. Here is my current config snippet. Tell me only the minimal fix needed:

```ts
export default defineConfig({
  server: { port: 1420, strictPort: true }
});
```
~~~~

#### `ip-06` (`improve-prompt`, lang=`pt`) — **OK** (532 ms)

~~~~text
Crie um script Bash que limpe arquivos de log antigos em `/var/log/app`, mantendo apenas os últimos 5 arquivos, e imprima quantos arquivos foram removidos.
~~~~

### Modelo: `openai/gpt-oss-120b`

#### `tr-01` (`translate-pt-en`, lang=`en`) — **OK** (641 ms)

~~~~text
Adjusted the validation in `crates/quickwrite-core/src/config/mod.rs` to block external HTTP and added `--dry-run` support to the deployment script.
~~~~

#### `tr-02` (`translate-pt-en`, lang=`en`) — **OK** (699 ms)

~~~~text
When `validate_url_policy` receives a URL with credentials, `AppConfig` should reject it before saving (see https://docs.rs/reqwest/latest/reqwest/).

```rust
let maxChars = 8_000;
assert!(validate_url_policy("https://api.groq.com/openai/v1", true).is_ok());
```

Can you confirm if `maxChars` is being applied in UTF-8?
~~~~

#### `tr-03` (`translate-pt-en`, lang=`en`) — **OK** (657 ms)

~~~~text
Analyze the deadlock in `tokio::select!` when the user cancels the request, explain the root cause, and run `cargo clippy --workspace --all-targets -- -D warnings`.
~~~~

#### `tr-04` (`translate-pt-en`, lang=`en`) — **OK** (656 ms)

~~~~text
Summary of the investigation on GNOME 50:
- Replaced `wl-clipboard` with [XDG Clipboard Portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html).
- Pasting now waits for `SelectionTransfer` before restoring the previous text.
- No focus stealing observed in `firefox` and `antigravity`.
~~~~

#### `tr-05` (`translate-pt-en`, lang=`en`) — **OK** (461 ms)

~~~~text
Hey, check out https://en.wikipedia.org/wiki/Rust_(programming_language) and run `cargo test --workspace` on your machine to see if the `restore_token` bug still occurs.
~~~~

#### `tr-06` (`translate-pt-en`, lang=`en`) — **OK** (670 ms)

~~~~text
I tried listing the models with `curl https://api.groq.com/openai/v1/models`, but got HTTP 401.

```bash
cargo run -p quickwrite-core --example benchmark -- --delay-ms 3000
```

```toml
[provider]
kind = "openai_compat"
base_url = "https://api.groq.com/openai/v1"
```

What is the most likely cause of this error when reading the `Oo7SecretStore`?
~~~~

#### `fx-01` (`fix-pt`, lang=`pt`) — **OK** (880 ms)

~~~~text
Fala, pessoal, eu já subi a correção no branch, mas ainda precisa rodar `git rebase -i` porque os commits ficaram meio bagunçados.
~~~~

#### `fx-02` (`fix-pt`, lang=`pt`) — **OK** (659 ms)

~~~~text
Quando compilamos com `--release` e `--locked`, o retorno da API em https://console.groq.com/docs/models não foi parseado corretamente:

```json
{
  "choices": [
    { "message": { "content": null } }
  ]
}
```

Nós precisamos tratar esse caso sem quebrar o texto original do usuário.
~~~~

#### `fx-03` (`fix-pt`, lang=`pt`) — **OK** (649 ms)

~~~~text
Por que o `UserSessionManager` chama `fetch_user_profile` duas vezes quando abrimos o arquivo `src/types/ipc.ts`?
~~~~

#### `fx-04` (`fix-pt`, lang=`pt`) — **OK** (687 ms)

~~~~text
Checklist antes de fechar a tarefa:
- conferir se `config.toml` não contém nenhuma chave de API
- validar permissão `0600` no arquivo `restore_token`
- garantir que os logs têm no máximo 5 arquivos rotacionados
~~~~

#### `fx-05` (`fix-pt`, lang=`pt`) — **OK** (665 ms)

~~~~text
A gente não conseguiu subir a build porque o serviço caiu ontem à noite, vou tentar de novo depois do almoço.
~~~~

#### `fx-06` (`fix-pt`, lang=`pt`) — **OK** (749 ms)

~~~~text
Se o usuário escrever [[QW_BLOCK_0]] no texto, o algoritmo precisa escolher outro prefixo antes de proteger https://example.com/docs e o bloco abaixo:

```sh
echo "sem colisao"
```

Assim não ocorre nenhum erro de substituição.
~~~~

#### `ip-01` (`improve-prompt`, lang=`pt`) — **OK** (583 ms)

~~~~text
Analise o arquivo `src/auth/token.rs`. A função `refresh_access_token` está confusa; refatore-a para melhorar a legibilidade e facilitar os testes, mantendo o comportamento atual. Em seguida, execute os testes usando a opção `--nocapture` para verificar se todos passam.
~~~~

#### `ip-02` (`improve-prompt`, lang=`pt`) — **OK** (546 ms)

~~~~text
A consulta está muito lenta em produção. Consulte a documentação https://postgresql.org/docs/current/indexes.html e indique qual índice pode melhorar o desempenho, sem criar uma nova tabela.

```sql
SELECT id, created_at FROM audit_events WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT 50;
```
~~~~

#### `ip-03` (`improve-prompt`, lang=`en`) — **OK** (466 ms)

~~~~text
Please write unit tests for `OpenAiCompatProvider` that verify timeout handling and `CancellationToken` cancellation using a local mock server. Do not add new crates and ensure the tests run quickly.
~~~~

#### `ip-04` (`improve-prompt`, lang=`pt`) — **OK** (544 ms)

~~~~text
Preciso ajustar `src/App.tsx`:
- exibir o nome do provedor configurado;
- exibir se `privacy_acknowledged` está ativo;
- executar `pnpm typecheck` ao final, sem alterar o CSS.
~~~~

#### `ip-05` (`improve-prompt`, lang=`en`) — **OK** (606 ms)

~~~~text
Check why the development proxy fails using the Vite documentation at https://vite.dev/config/. Here is my current configuration snippet. Provide only the minimal fix needed:

```ts
export default defineConfig({
  server: { port: 1420, strictPort: true }
});
```
~~~~

#### `ip-06` (`improve-prompt`, lang=`pt`) — **OK** (510 ms)

~~~~text
Crie um script Bash que limpe logs antigos em `/var/log/app`, mantendo apenas os últimos 5 arquivos e imprimindo quantos foram removidos.
~~~~

### Modelo: `qwen/qwen3.8-27b`

#### `tr-01` (`translate-pt-en`, lang=`en`) — **OK** (457 ms)

~~~~text
I adjusted the validation in `crates/quickwrite-core/src/config/mod.rs` to block external HTTP and added `--dry-run` support to the deploy script.
~~~~

#### `tr-02` (`translate-pt-en`, lang=`en`) — **OK** (357 ms)

~~~~text
When `validate_url_policy` receives a URL with credentials, `AppConfig` should reject it before saving (see https://docs.rs/reqwest/latest/reqwest/).

```rust
let maxChars = 8_000;
assert!(validate_url_policy("https://api.groq.com/openai/v1", true).is_ok());
```

Can you confirm whether `maxChars` is being applied in UTF-8?
~~~~

#### `tr-03` (`translate-pt-en`, lang=`en`) — **OK** (337 ms)

~~~~text
Analyze the deadlock in `tokio::select!` when the user cancels the request, explain the root cause, and run `cargo clippy --workspace --all-targets -- -D warnings`.
~~~~

#### `tr-04` (`translate-pt-en`, lang=`en`) — **OK** (385 ms)

~~~~text
Summary of the GNOME 50 investigation:
- Replaced `wl-clipboard` with [XDG Clipboard Portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html).
- Paste now waits for `SelectionTransfer` before restoring the previous text.
- Zero focus stealing observed in `firefox` and `antigravity`.
~~~~

#### `tr-05` (`translate-pt-en`, lang=`en`) — **OK** (300 ms)

~~~~text
Hey, check out https://en.wikipedia.org/wiki/Rust_(programming_language) and run `cargo test --workspace` on your machine to see if the `restore_token` bug still occurs.
~~~~

#### `tr-06` (`translate-pt-en`, lang=`en`) — **OK** (426 ms)

~~~~text
I tried listing models by running `curl https://api.groq.com/openai/v1/models`, but received HTTP 401.

```bash
cargo run -p quickwrite-core --example benchmark -- --delay-ms 3000
```

```toml
[provider]
kind = "openai_compat"
base_url = "https://api.groq.com/openai/v1"
```

What is the most likely cause of this error when reading from `Oo7SecretStore`?
~~~~

#### `fx-01` (`fix-pt`, lang=`pt`) — **OK** (388 ms)

~~~~text
fala pessoal, eu já subi a correção no branch, mas ainda precisa rodar `git rebase -i`, pq os commits ficaram meio bagunçados.
~~~~

#### `fx-02` (`fix-pt`, lang=`pt`) — **OK** (473 ms)

~~~~text
Quando compilamos com `--release` e `--locked`, o retorno da API em https://console.groq.com/docs/models não foi parseado corretamente:

```json
{
  "choices": [
    { "message": { "content": null } }
  ]
}
```

Precisamos tratar esse caso sem quebrar o texto original do usuário.
~~~~

#### `fx-03` (`fix-pt`, lang=`pt`) — **OK** (681 ms)

~~~~text
Por que o `UserSessionManager` chama `fetch_user_profile` duas vezes quando abrimos o arquivo `src/types/ipc.ts`?
~~~~

#### `fx-04` (`fix-pt`, lang=`pt`) — **OK** (408 ms)

~~~~text
Checklist antes de fechar a tarefa:
- conferi se `config.toml` não contém nenhuma chave de API
- validei permissão `0600` no arquivo `restore_token`
- garanti que os logs têm no máximo 5 arquivos rotacionados
~~~~

#### `fx-05` (`fix-pt`, lang=`pt`) — **OK** (531 ms)

~~~~text
agente não conseguiu subir a build pq o serviço caiu ontem à noite, vou tentar de novo depois do almoço.
~~~~

#### `fx-06` (`fix-pt`, lang=`pt`) — **OK** (365 ms)

~~~~text
Se o usuário escrever [[QW_BLOCK_0]] no texto, o algoritmo precisa escolher outro prefixo antes de proteger https://example.com/docs e o bloco abaixo:

```sh
echo "sem colisao"
```

Assim não ocorre nenhum erro de substituição.
~~~~

#### `ip-01` (`improve-prompt`, lang=`pt`) — **OK** (415 ms)

~~~~text
Refatore a função `refresh_access_token` no arquivo `src/auth/token.rs` para melhorar a legibilidade e a testabilidade, mantendo o comportamento atual inalterado. Em seguida, execute os testes com a flag `--nocapture`.
~~~~

#### `ip-02` (`improve-prompt`, lang=`pt`) — **OK** (331 ms)

~~~~text
A query abaixo está lenta em produção. Consulte a documentação em https://postgresql.org/docs/current/indexes.html e identifique qual índice pode otimizar o desempenho, sem criar novas tabelas:

```sql
SELECT id, created_at FROM audit_events WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT 50;
```
~~~~

#### `ip-03` (`improve-prompt`, lang=`en`) — **OK** (358 ms)

~~~~text
Write unit tests for `OpenAiCompatProvider` to verify timeout and `CancellationToken` cancellation behavior using a local mock server. Do not add new crates and ensure the tests run quickly.
~~~~

#### `ip-04` (`improve-prompt`, lang=`pt`) — **OK** (543 ms)

~~~~text
Ajuste `src/App.tsx` para:
- Exibir o nome do provedor configurado.
- Exibir o status de `privacy_acknowledged`.
- Executar `pnpm typecheck` ao final.
- Não modificar o CSS.
~~~~

#### `ip-05` (`improve-prompt`, lang=`en`) — **OK** (485 ms)

~~~~text
Check why the dev proxy fails using the [Vite](https://vite.dev/config/) documentation. Here is my current config snippet:

```ts
export default defineConfig({
  server: { port: 1420, strictPort: true }
});
```

Provide only the minimal fix needed.
~~~~

#### `ip-06` (`improve-prompt`, lang=`pt`) — **OK** (354 ms)

~~~~text
Crie um script Bash que limpa logs antigos em `/var/log/app`, mantendo apenas os 5 arquivos mais recentes e exibindo a quantidade de arquivos removidos.
~~~~

