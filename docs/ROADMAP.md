# Roadmap — QuickWrite (MVP v0.1)

**Status:** Fases 0, 1 e 2 aprovadas e concluídas (2026-12-15 — **17,5–17,6 MB RSS idle** via arquitetura de 2 processos). Próximo passo: `/grill-me` da Fase 3 (Núcleo de texto, provedores de IA e benchmark local).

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

## Fase 3 — Núcleo de texto, provedores de IA e benchmark local
**Objetivo:** entregar o pipeline confiável de mascaramento + provedores e escolher o modelo local com dados reais.
*Dependência:* Fase 2 concluída; instalação do Ollama autorizada pelo usuário.

- [ ] Implementar módulo determinístico de pré/pós-processamento: limite configurável de caracteres, mascaramento byte a byte de `` ```...``` `` e URLs, validação de placeholders e verificação de `` `inline code` ``.
- [ ] Implementar trait `AiProvider`, `OllamaProvider` (`/api/chat` com `keep_alive`, timeout e cancelamento) e `OpenAiCompatProvider` (com validação estrita de HTTPS para hosts não-loopback).
- [ ] Criar bateria fixa de benchmark (≥ 15 casos reais, 5 por operação, com código, URLs, flags e identificadores).
- [ ] Executar benchmark na RTX 3050 (4 GiB VRAM) comparando candidatos 3B–4B Q4_K_M (ex.: `qwen2.5:3b`/`qwen3:4b`, `gemma3:4b`, modelo PT/EN ~4B) medindo latência aquecida/fria, VRAM e qualidade.
- [ ] Registrar modelo padrão escolhido em `docs/DECISIONS.md` (fechando D-006).
- [ ] Implementar fluxo de erro/indisponibilidade local com notificação interativa pedindo consentimento explícito antes de enviar para API externa cadastrada.
- [ ] **Portão de saída:** testes automatizados do mascaramento e provedores em verde + benchmark documentado atingindo metas de latência e qualidade.

---

## Fase 4 — Operações do MVP e integração ponta a ponta
**Objetivo:** conectar atalhos, captura, processamento e substituição em ordem de prioridade real.
*Dependência:* Fases 1 e 3 concluídas.

- [ ] Integrar orquestrador completo (lock anti-concorrência, último original em RAM, restauração conservadora do clipboard, fallback seguro).
- [ ] Entregar operação **1ª prioridade: Traduzir PT → EN** ponta a ponta.
- [ ] Entregar operação **2ª prioridade: Corrigir português** ponta a ponta.
- [ ] Entregar operação **3ª prioridade: Melhorar prompt (mesmo idioma)** ponta a ponta.
- [ ] Integrar fluxo seguro para Terminais (`ptyxis` / `gnome-terminal` com `claude`/`codex`) conforme resultado da Fase 1.
- [ ] Integrar ações de notificação (restaurar original no clipboard / consentimento de API externa).
- [ ] **Portão de saída:** todas as 3 operações funcionando ponta a ponta em IDE, navegador, chat e terminal sem corromper texto nem enviar `Ctrl+C` ao terminal.

---

## Fase 5 — Interface de Configurações e experiência
**Objetivo:** tornar todas as configurações essenciais gerenciáveis sem editar arquivos manualmente.
*Dependência:* Fase 4 concluída.

- [ ] Construir janela de Configurações em React/TypeScript (criada sob demanda):
  - Atalhos (visualização/reconfiguração via Portal GlobalShortcuts);
  - Provedor local (URL, modelo, `keep_alive`, teste de conexão);
  - Provedor externo opcional (URL HTTPS, modelo, chave salva no GNOME Keyring, aviso explícito de privacidade, teste de conexão);
  - Limites e comportamento (teto de caracteres, timeout, restauração de clipboard, autostart XDG).
- [ ] Refinar estados visuais do ícone tray (`Idle/Local`, `Processando`, `Erro`) e mensagens de erro acionáveis.
- [ ] **Portão de saída:** fluxo completo de configuração testado sem tocar manualmente em `config.toml` e confirmação de destruição da WebView ao fechar.

---

## Fase 6 — Qualidade, auditoria de privacidade e entrega `.deb` (v0.1)
**Objetivo:** verificar todos os critérios de `docs/ACCEPTANCE_CRITERIA.md` e gerar instalação limpa no Ubuntu 26.04.
*Dependência:* Fase 5 concluída.

- [ ] Executar suite completa de testes automatizados (unitários + integração).
- [ ] Executar matriz manual de testes nos aplicativos-alvo (`antigravity`/`zed`/`code`, `firefox`, chat, `ptyxis`/`gnome-terminal`).
- [ ] Executar auditoria de privacidade/segurança (inspeção de logs, `config.toml`, Keyring, bloqueio HTTP externo, teste 100% offline com rede desligada).
- [ ] Medir latência final (mediana/p95/cold start) e RAM em idle.
- [ ] Gerar pacote **`.deb`**, realizar instalação limpa no Ubuntu 26.04 e validar `.desktop` + Portais XDG + autostart opcional.
- [ ] Atualizar `README.md` com instruções de uso, requisitos e versão v0.1.
- [ ] **Portão de saída:** todos os itens de `docs/ACCEPTANCE_CRITERIA.md` marcados como aprovados e revisão final do usuário concluída.
