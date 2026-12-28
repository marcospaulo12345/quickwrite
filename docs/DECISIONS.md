# Registro de decisões — QuickWrite

**Regra:** uma sugestão do agente não é uma decisão. Só registrar como `Aprovada` depois de confirmação explícita do usuário.

---

## Tabela resumo

| ID | Tema | Status | Decisão | Justificativa / consequências |
|---|---|---|---|---|
| D-001 | Escopo do MVP e operações | Aprovada | 3 operações estritamente separadas (1º Traduzir PT→EN, 2º Corrigir PT, 3º Melhorar prompt mantendo idioma); perfil cirúrgico/enxuto; sem preview; editores ricos, X11 e histórico em disco adiados. | Máxima previsibilidade por operação, menor risco de alucinação em modelos 3B–4B e foco no uso diário real. Traduzir + melhorar em PT exigirá 2 acionamentos intencionais. |
| D-002 | Framework desktop e isolamento de processos | Aprovada (refinada na Fase 2) | **Arquitetura de 2 processos no mesmo `.deb`**: daemon residente Rust puro (`quickwrite` + tray `ksni`, **17,6 MB RSS**) + UI de Configurações sob demanda em **Tauri 2** (`quickwrite-settings`, encerra ao fechar). | Medição real na Fase 2 mostrou que Tauri 2 em processo único no Linux/NVIDIA retinha 270 MB RSS após fechar a janela (`WebKitNetworkProcess` + EGL). A separação em subprocesso manteve Tauri 2 + React/TS e reduziu o idle pós-fechamento em 15× (para 17,6 MB RSS). |
| D-003 | Linguagem do backend desktop | Aprovada | **Rust** (com `ashpd` para Portais XDG, `tokio` e `reqwest`). | Baixo consumo de RAM em background (meta ≤ 50 MB idle), tipagem forte e acesso direto às bibliotecas referência de Portais XDG/libei no Linux (`ashpd`/`reis`). |
| D-004 | Framework de interface | Aprovada | **React + TypeScript** apenas para a janela de Configurações sob demanda (+ ícone tray nativo). | Familiaridade de desenvolvimento e facilidade de manutenção da tela de Configurações sem carregar WebView durante o uso em background. |
| D-005 | Integração com atalhos, entrada e clipboard | Aprovada (validada na Fase 1) | **Wayland-only (Ubuntu 26.04 / GNOME 50)** via Portais XDG oficiais (`GlobalShortcuts` + `RemoteDesktop`/`libei` com `restore_token` + **`org.freedesktop.portal.Clipboard`**), sem `sudo` e sem `ydotool`. | Validado empiricamente na Fase 1 ([PHASE1_REPORT.md](PHASE1_REPORT.md)): sessão inicia em 4–6 ms, captura em ~47 ms e colagem confirmada via `SelectionTransfer` em ~47 ms (zero roubo de foco). `wl-clipboard` foi substituído no fluxo principal pelo Portal Clipboard porque roubava foco no Mutter. |
| D-006 | Motor de IA e modelo padrão | Aprovada (revisada e validada na Fase 3) | **API-only no MVP v0.1** via adaptador genérico **OpenAI-compatible (`OpenAiCompatProvider`)**, mantendo a trait `AiProvider` e `ProviderKind` extensíveis para reintroduzir motor local (ex.: Ollama) no futuro. Modelo padrão aprovado via benchmark real na Groq (18 casos): **`openai/gpt-oss-120b`** (`18/18`, `649 ms` p50, `880 ms` p95), com `qwen/qwen3.8-27b` (`388 ms` p50) como alternativa rápida. | Revisado em 2026-12-28 por pressão de memória no PC do usuário; elimina consumo de RAM/VRAM de inferência local mantendo o app em ~17,6 MB idle e entregando latência sub-segundo + qualidade superior em PT/EN. |
| D-007 | Provedor API, consentimento e tratamento de falhas | Aprovada (revisada na Fase 3) | Adaptador genérico **OpenAI-compatible** (`/chat/completions`, sem redirects HTTP), usando **Groq** (`https://api.groq.com/openai/v1`) como preset padrão, **consentimento único explícito na configuração** (`privacy_acknowledged = true`) e política **fail-fast (0 retries automáticos)** em erros HTTP (`401`/`429`/`5xx`), timeout, cancelamento ou saída inválida. | Sem motor local na v0.1, confirmação por notificação a cada atalho quebraria a UX direta; o bloqueio estrito até `privacy_acknowledged = true` + chave no Keyring garante opt-in consciente, e fail-fast protege latência e cota gratuita (RPM/RPD). |
| D-008 | Política de privacidade e segurança | Aprovada (revisada na Fase 3) | Zero envio antes de `privacy_acknowledged = true` + API key no GNOME Keyring (`oo7`); zero texto em disco, `config.toml` ou logs; **HTTPS obrigatório** para qualquer host externo (`http://` permitido apenas para `localhost`/`127.0.0.1`/`[::1]`); URLs com credenciais embutidas bloqueadas; sem `sudo` e sem auto-updater. | Mantém as mesmas garantias de minimização de dados e proteção de credenciais no modo API-only, com aviso explícito sobre termos de treino/logging do provedor configurado (Groq não treina no plano gratuito). |
| D-009 | Persistência de configurações, segredos e logs | Aprovada (validada na Fase 2) | `~/.config/quickwrite/config.toml` não destrutivo (XDG); API keys exclusivamente no GNOME Keyring via **`oo7`**; `restore_token` em `~/.local/state/quickwrite/restore_token` (`0600`); logs tipados em `~/.local/state/quickwrite/logs/` (rotação diária, máx. 5 arquivos). | Validado na Fase 2 (12 testes unitários + roundtrip real no GNOME Keyring 50). Manter `restore_token` em `0600` evita travar portal no boot caso o Keyring esteja bloqueado em autologin. |
| D-010 | Distribuição no Ubuntu | Aprovada | Pacote **`.deb`** nativo do Tauri 2 (instalando `.desktop` com App ID reverse-DNS) + autostart opcional (`~/.config/autostart/`) + atualização manual. | Atende requisito de `.desktop` do `GlobalShortcuts` portal sem barreiras de sandbox (Flatpak/Snap) para acessar Ollama em `localhost` e `wl-clipboard`. |
| D-011 | Fluxo com/sem seleção e substituição | Aprovada | Sem seleção → nada feito + notificação discreta; com seleção → substituição direta nas 3 operações + fallback seguro clipboard + restauração conservadora do clipboard (texto) + último original em RAM. | Evita janelas intrusivas e envio acidental de clipboard antigo/sensível, mantendo rede de segurança contra falhas e mudança de foco. |
| D-012 | Suporte a Terminais (`ptyxis` / `gnome-terminal`) | Aprovada (validada na Fase 1) | **Modo explícito de clipboard** para Terminais na v0.1 (sem AT-SPI2 e sem extensão GNOME); nunca enviar `Ctrl+C` nem colar cegamente em terminais. | Sonda AT-SPI2 da Fase 1 comprovou que, com `toolkit-accessibility = false` (padrão Ubuntu), o AT-SPI2 não detecta foco de Antigravity nem `ptyxis`, e `Ctrl+C` no terminal gera `SIGINT` ao vivo. |
| D-013 | Preservação de código e formatação | Aprovada (refinada na Fase 3) | Proteção híbrida determinística em Rust puro (sem `regex`): mascaramento byte a byte de `` ```...``` `` (e `~~~...~~~`) e URLs com prevenção de colisão de placeholders + **`` `inline code` `` visível ao modelo e validado deterministicamente pós-resposta** (aborto seguro se alterado/omitido) + delimitação `<text>...</text>` + teto configurável (`8.000` chars Unicode). | Elimina corrupção de blocos/URLs sem perder contexto gramatical em `` `inline code` ``, impede que o modelo execute/responda prompts imperativos e valida 100% na bateria de 18 casos. |
| D-014 | Critérios objetivos de aceitação (v0.1) | Aprovada (revisada na Fase 3) | Mediana ≤ 3,0 s e p95 ≤ 5,0 s via API externa HTTPS (AC-22 de VRAM/carga a frio marcada como N/A enquanto local adiado); ≤ 50 MB RSS idle; ≥ 15 casos reais (18 implementados) com 100% preservação `` ``` ``/URLs/`` `inline` `` e 0% preâmbulos; matriz IDE/browser/chat/terminal + auditoria de privacidade/Keyring/logs. | Mantém a mesma régua objetiva de UX e qualidade adaptada ao modo API-only, calibrada com medições reais na Groq (649 ms p50 / 880 ms p95 no `openai/gpt-oss-120b`). |
| D-015 | App ID oficial (reverse-DNS) | Aprovada | **`io.github.marcospaulo12345.QuickWrite`** (registrado via `org.freedesktop.host.portal.Registry` + `.desktop`). | Alinhado ao repositório GitHub real (`marcospaulo12345/quickwrite`), validado no `xdg-desktop-portal` 1.21 na Fase 1. |

---

## Detalhamento das decisões

### D-001 — Escopo do MVP e operações
- **Data:** 2026-12-14 · **Status:** Aprovada
- **Pergunta/problema:** Quais operações entram no MVP, como se separam e qual a prioridade entre elas?
- **Opções consideradas:** (1) 3 operações com "Melhorar prompt" já saindo em inglês; (2) 3 operações estritamente separadas mantendo idioma em "Melhorar prompt"; (3) 2 operações combinadas; (4) apenas 1 operação inicial.
- **Decisão escolhida:** 3 operações estritamente separadas — **1º Traduzir PT→EN fiel**, **2º Corrigir PT**, **3º Melhorar prompt (mantendo idioma original)**, todas com perfil cirúrgico e enxuto.
- **Motivo:** Previsibilidade total (cada comando tem responsabilidade única) e utilidade também para melhorar prompts em português.
- **Consequências e riscos:** Para transformar um rascunho em português em um prompt melhorado em inglês, o usuário executará 2 comandos em sequência.

### D-002 / D-003 / D-004 — Stack técnica e isolamento de processos (Daemon Rust + Tauri 2 / React)
- **Data:** 2026-12-14 (refinada e validada em 2026-12-15 na Fase 2) · **Status:** Aprovada
- **Pergunta/problema:** Qual stack entrega melhor equilíbrio entre integração GNOME Wayland, consumo de RAM (≤ 50 MB RSS), controle de código e UI React/TS?
- **Opções consideradas:** (1) Tauri 2 processo único; (2) **Workspace de 2 processos: daemon Rust puro (`quickwrite` + `ksni`) + subprocesso Tauri 2 / React (`quickwrite-settings`) sob demanda**; (3) GTK4 nativo sem React; (4) flexibilizar meta de RAM para ~270 MB.
- **Decisão escolhida:** **Cargo Workspace de 3 crates** (`quickwrite-core`, `quickwrite-daemon` → `quickwrite` com `ksni` + Unix socket, e `src-tauri` → `quickwrite-settings` em Tauri 2 + React/TypeScript).
- **Motivo:** Na Fase 2, o Tauri 2 em processo único mediu 82 MB no boot e **270 MB pós-fechamento** (`WebKitNetworkProcess` + NVIDIA EGL retidos no processo GTK). Com o daemon separado (linkando apenas `libc`/`libm`/`libgcc_s`), a medição real caiu para **17,5 MB no boot e 17,6 MB após fechar Configurações** (0 processos WebKit vivos), preservando 100% da UI em React/TypeScript.
- **Consequências e riscos:** O empacotamento `.deb` na Fase 6 deverá incluir ambos os binários irmãos (`/usr/bin/quickwrite` e `/usr/bin/quickwrite-settings`), com `.desktop` apontando para `/usr/bin/quickwrite`. `tauri-plugin-global-shortcut` **não** é usado no Wayland.

### D-005 — Integração Ubuntu 26.04 / GNOME 50 Wayland (atalhos, entrada e clipboard)
- **Data:** 2026-12-14 (validada em 2026-12-15) · **Status:** Aprovada (validada na Fase 1)
- **Pergunta/problema:** Como suportar atalhos globais, captura de seleção e substituição no Ubuntu 26.04 (GNOME 50 Wayland-only)?
- **Opções consideradas:** (1) Wayland-only via Portais XDG (`GlobalShortcuts` + `RemoteDesktop` + `Clipboard` com `restore_token`), sem `sudo`; (2) `wl-clipboard` + `RemoteDesktop`; (3) `ydotool` (`/dev/uinput`) com `sudo`; (4) extensão GNOME Shell; (5) Wayland + X11.
- **Decisão escolhida:** **Wayland-only** via **Portais XDG oficiais (`GlobalShortcuts` + `RemoteDesktop`/`libei` + `org.freedesktop.portal.Clipboard`)**, sem `sudo` e sem `ydotool`.
- **Motivo:** A Fase 1 comprovou que `wl-copy`/`wl-paste` roubam foco no Mutter (quebrando `Ctrl+C`), enquanto `org.freedesktop.portal.Clipboard` + `RemoteDesktop`/`libei` com rastreamento de `serial` e `depressed_mods` completou captura + colagem confirmada + restauração em ~215 ms em IDE e navegador, iniciando em 4–6 ms via `restore_token` (ver [PHASE1_REPORT.md](PHASE1_REPORT.md)).
- **Consequências e riscos:** Requer loop próprio sobre `AsyncFd<ei::Context>` (contornando bug de lost-wakeup do `reis 0.6.1`), rastreamento de `session_is_owner` para leituras consecutivas do clipboard restaurado e feature `screencast` habilitada no `ashpd 0.14.3`. Plano B `ydotool` descartado para o MVP.
- **Fontes consultadas:** [XDG Portal GlobalShortcuts](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html), [XDG Portal RemoteDesktop](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [XDG Portal Clipboard](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html), [docs.rs/ashpd](https://docs.rs/ashpd/latest/ashpd/).

### D-006 — Motor de IA (pivot API-only na Fase 3) e modelo padrão
- **Data:** 2026-12-14 (revisada e validada em 2026-12-28 na Fase 3) · **Status:** Aprovada (modelo padrão `openai/gpt-oss-120b`)
- **Pergunta/problema:** Com o consumo elevado de memória do PC, devemos rodar modelos localmente via Ollama agora ou focar em API externa no MVP v0.1?
- **Opções consideradas:** (1) **API-only na Fase 3 via `OpenAiCompatProvider` mantendo `AiProvider` extensível para local no futuro**; (2) API padrão mantendo campos `local_provider` inativos; (3) implementar ambos (`OpenAiCompatProvider` + `OllamaProvider` mockado).
- **Decisão escolhida:** **API-only no MVP v0.1** com adaptador genérico `OpenAiCompatProvider` (preset Groq `https://api.groq.com/openai/v1`) e schema limpo `[provider]` com `kind` extensível para eventual retorno ao motor local no futuro.
- **Resultado do benchmark real na Groq ([PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)):** entre os 3 modelos de texto ativos na conta gratuita (`openai/gpt-oss-120b`, `qwen/qwen3.8-27b`, `openai/gpt-oss-20b`), **`openai/gpt-oss-120b`** entregou **18/18 (100% preservação)**, **0% preâmbulos**, **649 ms p50 / 880 ms p95** e melhor precisão em revisão de português (`fx-01`/`fx-04`/`fx-05`); `qwen/qwen3.8-27b` (`388 ms p50`) fica como alternativa ultrarrápida; `openai/gpt-oss-20b` foi descartado por 2 truncamentos (`finish_reason: length`).
- **Motivo:** Zero impacto de VRAM/RAM local no dia a dia do usuário, latência sub-segundo e salto significativo de fidelidade em relação a modelos 3B–4B locais.

### D-007 / D-008 — Consentimento, privacidade e resiliência no modo API-only
- **Data:** 2026-12-14 (revisada em 2026-12-28 na Fase 3) · **Status:** Aprovada
- **Pergunta/problema:** Como equilibrar privacidade, fluidez de uso e cota gratuita no modo somente API?
- **Decisão escolhida:** Consentimento único explícito na configuração (`privacy_acknowledged = true`), chave obrigatoriamente no GNOME Keyring (`oo7`, chave `provider_api_key`), HTTPS obrigatório para qualquer host não-loopback (`http://` permitido apenas em `localhost`/`127.0.0.1`/`[::1]`), zero redirects HTTP, política **fail-fast (0 retries automáticos)** com erros tipados/sanitizados e zero texto em disco ou logs.
- **Motivo:** Impede qualquer tráfego antes da configuração consciente do usuário, mantém o acionamento por atalho sem popups repetitivos e evita desperdiçar cota de RPM/RPD em retries cegos.
- **Fontes consultadas:** [Groq Models](https://console.groq.com/docs/models), [Groq Terms](https://console.groq.com/docs/terms), [Gemini API Terms](https://ai.google.dev/gemini-api/terms), [OpenRouter Provider Logging](https://openrouter.ai/docs/provider-logging).

### D-009 / D-010 — Persistência, segredos, logs e distribuição no Ubuntu
- **Data:** 2026-12-14 · **Status:** Aprovada
- **Pergunta/problema:** Como persistir configurações, proteger chaves, registrar logs e distribuir no Ubuntu?
- **Decisão escolhida:** `~/.config/quickwrite/config.toml` (XDG), chaves exclusivamente no **GNOME Keyring (Secret Service)**, zero histórico de textos em disco, logs somente com metadados em `~/.local/state/quickwrite/`, empacotamento em **`.deb`** nativo do Tauri 2 (com `.desktop` reverse-DNS), autostart opcional e atualização manual.
- **Motivo:** Máxima segurança e compatibilidade nativa com `GlobalShortcuts` portal no Ubuntu 26.04 sem complexidade de auto-updater ou sandbox de Flatpak/Snap.

### D-011 / D-012 / D-013 / D-014 / D-015 — Fluxo, Terminais, Preservação de Código, Aceitação e App ID
- **Data:** 2026-12-14 (D-012 e D-015 fechadas/confirmadas em 2026-12-15) · **Status:** Aprovada
- **Resumo:**
  - **D-011:** Sem seleção → notificação discreta; com seleção → substituição direta + fallback clipboard + restauração conservadora do clipboard (texto) + último original em RAM.
  - **D-012 (validada na Fase 1):** AT-SPI2 rejeitado no padrão do Ubuntu (`toolkit-accessibility = false`); Terminais (`ptyxis`, `gnome-terminal`) usarão **modo explícito de clipboard** na v0.1 (sem extensão GNOME e sem nunca enviar `Ctrl+C`/colar cegamente).
  - **D-013:** Mascaramento determinístico de `` ```...``` `` e URLs (restauração byte a byte + aborto seguro) + preservação de `` `inline` `` e texto/Markdown + limite configurável (~8.000 chars); sem HTML/RTF.
  - **D-014:** Critérios quantitativos e verificáveis registrados em `docs/ACCEPTANCE_CRITERIA.md`.
  - **D-015:** App ID oficial `io.github.marcospaulo12345.QuickWrite` (validado com `org.freedesktop.host.portal.Registry` + `.desktop` na Fase 1).
