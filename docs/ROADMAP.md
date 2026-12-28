# Roadmap — QuickWrite (MVP v0.1)

**Status:** **QuickWrite MVP v0.1.0 concluído e aprovado** (Fases 0–6 fechadas em 2026-12-28: `quickwrite_0.1.0_amd64.deb` 8,0 MB instalado limpo no Ubuntu 26.04, **19,0 MB RSS idle**, 0 processos WebKitGTK pós-fechamento, 46/46 testes, `ZERO_SECRETS_FOUND` — ver [PHASE6_AUDIT.md](PHASE6_AUDIT.md)).

**Regra de execução:** cada entrega deve seguir [GRILLING_WORKFLOW.md](GRILLING_WORKFLOW.md) (uma entrega pequena por vez, plano aprovado antes de editar/instalar, revisão de diff e testes reais executados).

---

## Fase 0 — Descoberta e especificação
- [x] Inspecionar repositório e ambiente real (Ubuntu 26.04.1 LTS, GNOME 50.1 Wayland, RTX 3050 4 GiB, 14 GiB RAM).
- [x] Conduzir entrevista completa (`/grill-me`) cobrindo os 14 tópicos.
- [x] Consolidar decisões em `docs/PRODUCT_BRIEF.md`, `docs/ARCHITECTURE.md`, `docs/DECISIONS.md`, `docs/ROADMAP.md`, `docs/ACCEPTANCE_CRITERIA.md` e `docs/RISKS.md`.
- [x] **Portão de saída:** revisão e aprovação explícita dos 6 documentos pelo usuário.

---

## Fase 1 — Prova técnica de viabilidade no Ubuntu 26.04 / GNOME 50 Wayland
**Objetivo:** eliminar os maiores riscos técnicos (Wayland/Mutter) **antes** de construir UI ou integrações completas.
*Pré-requisito:* aprovação explícita do usuário para instalar toolchain Rust (`cargo`/`rustc`) e bibliotecas de desenvolvimento necessárias. *(Concluído: `rustup`/`rustc 1.100.1` instalado sem `sudo`.)*

- [x] Validar registro e disparo de atalho global via `org.freedesktop.portal.GlobalShortcuts` (`ashpd`) com arquivo `.desktop` reverse-DNS (`io.github.marcospaulo12345.QuickWrite`).
- [x] Validar injeção de teclas (`Ctrl+C` / `Ctrl+V`) via `org.freedesktop.portal.RemoteDesktop` (`ashpd` + `reis`/`libei`), incluindo persistência de `persist_mode` / `restore_token` entre reinícios (4–6 ms, sem diálogo repetitivo).
- [x] Validar leitura/escrita de clipboard e restauração segura: descoberto roubo de foco no `wl-clipboard` e validado **`org.freedesktop.portal.Clipboard`** com `SelectionTransfer` (~47 ms, zero roubo de foco) em Antigravity e navegador.
- [x] Validar captura de "sem texto selecionado" sem falso positivo com conteúdo antigo do clipboard (`SelectionOwnerChanged` ausente -> clipboard preservado).
- [x] Testar detecção de janela ativa/terminal (`ptyxis`/`gnome-terminal`) via AT-SPI2 somente leitura (`toolkit-accessibility = false`); confirmado não confiável e formalizado o modo explícito de clipboard ([D-012](DECISIONS.md)).
- [x] Testar notificação interativa com botões de ação via `org.freedesktop.Notifications` no GNOME 50 (`action_id = "send_cloud"` recebido).
- [x] **Portão de saída:** revisão e aprovação explícita pelo usuário do relatório [PHASE1_REPORT.md](PHASE1_REPORT.md) e do diff da Fase 1 antes de iniciar a Fase 2.

---

## Fase 2 — Fundação e arquitetura (Daemon Rust + Tauri 2 + React/TS)
**Objetivo:** criar a estrutura limpa do aplicativo, controles de memória e pipeline de qualidade.
*Dependência:* Fase 1 concluída e aprovada.

- [x] Inicializar workspace Cargo (`quickwrite-core`, `quickwrite-daemon`, `src-tauri/quickwrite-settings`) + frontend React/TypeScript (`pnpm`/Vite) com estrutura modular (`core`, `platform`, `providers`, `text`, `config`, `secrets`, `logging`).
- [x] Configurar lint, formatação e testes automatizados (`cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` 12/12, `tsc --noEmit`, `eslint .`).
- [x] Implementar ícone na barra superior (`ksni` StatusNotifierItem) + instância única (Unix socket `0600`) + subprocesso Tauri 2 sob demanda (`quickwrite-settings`, encerra ao fechar no `X`), validando **17,5 MB RSS no boot** e **17,6 MB RSS pós-fechamento** (meta ≤ 50 MB).
- [x] Implementar persistência não destrutiva de config XDG (`~/.config/quickwrite/config.toml`), `restore_token` (`0600`), integração com GNOME Keyring (`oo7`, roundtrip real validado) e logger sanitizado com rotação (máx. 5 arquivos) em `~/.local/state/quickwrite/logs/`.
- [x] **Portão de saída:** revisão do diff e aprovação explícita pelo usuário antes de iniciar a Fase 3.

---

## Fase 3 — Núcleo de texto, provedor de IA (API-only) e benchmark real na Groq
**Objetivo:** entregar o pipeline determinístico de mascaramento + provedor genérico `OpenAiCompatProvider` (mantendo `AiProvider` extensível para local no futuro) e escolher o modelo padrão com dados reais da Groq.
*Dependência:* Fase 2 concluída; pivot para modo API-only aprovado pelo usuário (motor local/Ollama adiado para poupar memória do PC).

- [x] Atualizar `AppConfig` para schema limpo `[provider]` (`kind` extensível, HTTPS externo obrigatório, `privacy_acknowledged`) e sincronizar `AppStatus` no daemon e na UI diagnóstica.
- [x] Implementar módulo determinístico de pré/pós-processamento em Rust puro (sem `regex`): limite configurável de caracteres Unicode, mascaramento byte a byte de `` ```...``` ``/`~~~...~~~` e URLs com prevenção de colisão, validação de placeholders, verificação determinística de `` `inline code` `` e normalização segura de NBSP/NNBSP.
- [x] Implementar trait `AiProvider`, prompts cirúrgicos com delimitação `<text>...</text>`, `OpenAiCompatProvider` (`/chat/completions`, fail-fast 0 retries, timeout, `CancellationToken`, sem redirects, chave via GNOME Keyring `oo7`) e pipeline integrado `run_transform_pipeline`.
- [x] Criar bateria fixa de benchmark com **18 casos reais** (6 por operação, com blocos cercados, `` `inline code` ``, URLs, flags, identificadores e prompts imperativos) e runner CLI (`examples/benchmark.rs`).
- [x] Executar benchmark real na Groq comparando os 3 modelos de texto ativos (`openai/gpt-oss-120b`, `qwen/qwen3.8-27b`, `openai/gpt-oss-20b`), medindo latência p50/p95, integridade e qualidade ([PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)).
- [x] Documentar resultados e recomendar modelo padrão (`openai/gpt-oss-120b`: 18/18, 0% preâmbulos, 649 ms p50 / 880 ms p95) em [DECISIONS.md](DECISIONS.md).
- [x] **Portão de saída:** revisão do diff e aprovação explícita pelo usuário do modelo padrão (`openai/gpt-oss-120b`) e da entrega da Fase 3 antes de iniciar a Fase 4.

---

## Fase 4 — Operações do MVP e integração ponta a ponta
**Objetivo:** conectar atalhos, captura, processamento e substituição em ordem de prioridade real.
*Dependência:* Fases 1 e 3 concluídas.

- [x] Integrar orquestrador completo (lock anti-concorrência, cancelamento via `CancellationToken`, último original em RAM, recarga dinâmica de `config.toml`, restauração conservadora do clipboard, fallback seguro quando `SelectionTransfer` não confirma e reconexão automática EIS via `restore_token`).
- [x] Entregar operação **1ª prioridade: Traduzir PT → EN** ponta a ponta (`<Super><Alt>t`, validado ao vivo em 353–606 ms).
- [x] Entregar operação **2ª prioridade: Corrigir português** ponta a ponta (`<Super><Alt>c`, validado ao vivo em 465 ms).
- [x] Entregar operação **3ª prioridade: Melhorar prompt (mesmo idioma)** ponta a ponta (`<Super><Alt>p`, validado ao vivo em 604 ms).
- [x] Integrar fluxo seguro para Terminais (`ptyxis` / `gnome-terminal` com `claude`/`codex`) via modo explícito de clipboard (`<Super><Alt><Shift>t/c/p` + submenu no tray, validado ao vivo em 354 ms sem `Ctrl+C`/`SIGINT`).
- [x] Integrar ações de notificação (`[Restaurar original]` no modo clipboard e fallback, avisos acionáveis de erro/sem seleção/concorrência e item no tray para restaurar último original / cancelar operação / reconectar portais).
- [x] **Portão de saída:** revisão do diff e aprovação explícita pelo usuário da entrega da Fase 4 antes de iniciar a Fase 5.

---

## Fase 5 — Interface de Configurações e experiência
**Objetivo:** tornar todas as configurações essenciais gerenciáveis sem editar arquivos manualmente.
*Dependência:* Fase 4 concluída.

- [x] Construir janela de Configurações em React/TypeScript (criada sob demanda em 4 abas: `Provedor IA`, `Atalhos`, `Comportamento`, `Diagnóstico`):
  - Atalhos (visualização ao vivo dos 6 atalhos via daemon `ListShortcuts` + botão *Abrir Atalhos do GNOME* + edição opcional de preferenciais);
  - Provedor de IA OpenAI-compatible (presets Groq/OpenRouter/Personalizado, URL HTTPS, botão *Carregar modelos* via `GET /models`, chave no GNOME Keyring sem exposição em texto plano, aviso + aceite de privacidade, botão *Testar conexão* validado em 624 ms);
  - Limites e comportamento (teto de caracteres, timeouts, restauração de clipboard, autostart XDG `~/.config/autostart/`).
- [x] Refinar estados visuais do ícone tray (`Pronto`, `Não configurado`, `Processando`, `Erro`), exibir detalhe resumido do último erro, sincronizar mudanças em tempo real via Unix socket (`CONFIG_UPDATED`) e adicionar botão `[Abrir Configurações]` em notificações de erro de config/chave/modelo.
- [x] **Portão de saída:** revisão do diff e aprovação explícita pelo usuário do fluxo de Configurações e da entrega da Fase 5 antes de iniciar a Fase 6.

---

## Fase 6 — Qualidade, auditoria de privacidade e entrega `.deb` (v0.1)
**Objetivo:** verificar todos os critérios de `docs/ACCEPTANCE_CRITERIA.md` e gerar instalação limpa no Ubuntu 26.04.
*Dependência:* Fase 5 concluída.

- [x] Executar suite completa de testes automatizados (unitários + integração: **46/46** `cargo test`, `clippy`, `fmt`, `tsc`, `eslint`, `vite build`).
- [x] Executar matriz manual de testes nos aplicativos-alvo (`antigravity`, `firefox`, chat, `ptyxis`/`gnome-terminal`) e no pacote `.deb` instalado (`/usr/bin/quickwrite`).
- [x] Executar auditoria de privacidade/segurança (`ZERO_SECRETS_FOUND` em logs e `config.toml`, Keyring `oo7`, permissões `0600` em `restore_token` e `quickwrite.sock`, bloqueio HTTP externo e bloqueio sem `privacy_acknowledged`).
- [x] Medir latência final (benchmark 649 ms p50 / 880 ms p95; instalado 617 ms) e RAM em idle (**19,0 MB RSS** no `/usr/bin/quickwrite` stripped).
- [x] Gerar pacote **`.deb`** (`scripts/build-deb.sh` → `quickwrite_0.1.0_amd64.deb`, 8,0 MB), realizar instalação limpa no Ubuntu 26.04 (sem override em `~/.local/share/applications/`) e validar `/usr/share/applications/io.github.marcospaulo12345.QuickWrite.desktop` + Portais XDG + subprocesso `/usr/bin/quickwrite-settings`.
- [x] Atualizar `README.md` com instruções de uso, requisitos e versão v0.1 e registrar relatório final em [PHASE6_AUDIT.md](PHASE6_AUDIT.md).
- [x] **Portão de saída:** revisão final do diff e aprovação explícita pelo usuário encerrando a entrega v0.1.
