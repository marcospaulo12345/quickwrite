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
| D-006 | Motor e modelo local | Aprovada (estratégia; modelo final na Fase 3) | **Ollama** como motor local padrão (`keep_alive` para liberar VRAM) + interface compatível com `llama-server`; classe **3B–4B Q4_K_M** escolhida por benchmark na Fase 3. | RTX 3050 tem 4 GiB VRAM e RAM do sistema fica apertada (~11/14 GiB usados); modelos 7B/8B não cabem em VRAM. Benchmark real evita escolha no escuro. |
| D-007 | Provedores externos gratuitos | Aprovada | Adaptador genérico **OpenAI-compatible** (opt-in, ex.: Groq/OpenRouter), **sem fallback silencioso**: em falha do local, perguntar via notificação interativa antes de enviar. | Evita acoplamento a SDK proprietário, garante resiliência quando Ollama estiver desligado e respeita privacidade com consentimento explícito por ocorrência. |
| D-008 | Política de privacidade e segurança | Aprovada | Local/offline por padrão; zero texto em disco e logs; chaves apenas no GNOME Keyring; HTTPS obrigatório para APIs externas; sem `sudo` e sem auto-updater no MVP. | Minimiza risco de vazamento de código ou segredos em logs, arquivos de config ou planos gratuitos que usam prompts para treino (ex.: Gemini Free Tier fora de EEA/UK). |
| D-009 | Persistência de configurações, segredos e logs | Aprovada (validada na Fase 2) | `~/.config/quickwrite/config.toml` não destrutivo (XDG); API keys exclusivamente no GNOME Keyring via **`oo7`**; `restore_token` em `~/.local/state/quickwrite/restore_token` (`0600`); logs tipados em `~/.local/state/quickwrite/logs/` (rotação diária, máx. 5 arquivos). | Validado na Fase 2 (12 testes unitários + roundtrip real no GNOME Keyring 50). Manter `restore_token` em `0600` evita travar portal no boot caso o Keyring esteja bloqueado em autologin. |
| D-010 | Distribuição no Ubuntu | Aprovada | Pacote **`.deb`** nativo do Tauri 2 (instalando `.desktop` com App ID reverse-DNS) + autostart opcional (`~/.config/autostart/`) + atualização manual. | Atende requisito de `.desktop` do `GlobalShortcuts` portal sem barreiras de sandbox (Flatpak/Snap) para acessar Ollama em `localhost` e `wl-clipboard`. |
| D-011 | Fluxo com/sem seleção e substituição | Aprovada | Sem seleção → nada feito + notificação discreta; com seleção → substituição direta nas 3 operações + fallback seguro clipboard + restauração conservadora do clipboard (texto) + último original em RAM. | Evita janelas intrusivas e envio acidental de clipboard antigo/sensível, mantendo rede de segurança contra falhas e mudança de foco. |
| D-012 | Suporte a Terminais (`ptyxis` / `gnome-terminal`) | Aprovada (validada na Fase 1) | **Modo explícito de clipboard** para Terminais na v0.1 (sem AT-SPI2 e sem extensão GNOME); nunca enviar `Ctrl+C` nem colar cegamente em terminais. | Sonda AT-SPI2 da Fase 1 comprovou que, com `toolkit-accessibility = false` (padrão Ubuntu), o AT-SPI2 não detecta foco de Antigravity nem `ptyxis`, e `Ctrl+C` no terminal gera `SIGINT` ao vivo. |
| D-013 | Preservação de código e formatação | Aprovada | Proteção híbrida: mascaramento determinístico de blocos `` ```...``` `` e URLs (restauração byte a byte + aborto seguro se corromper placeholder) + preservação de `` `inline` `` e texto/Markdown + teto configurável (~8.000 chars). | Elimina corrupção de blocos de código comum em modelos 3B–4B locais e evita travamentos por seleções gigantes. |
| D-014 | Critérios objetivos de aceitação (v0.1) | Aprovada | Mediana ≤ 3,0 s (p95 ≤ 5,0 s) aquecido e ≤ 10 s a frio na RTX 3050; ≤ 50 MB RSS idle; ≥ 15 casos reais com 100% preservação `` ``` ``/URLs e 0% preâmbulos; matriz IDE/browser/chat/terminal + auditoria privacidade/offline. | Fornece definição objetiva e verificável de pronto, calibrada ao hardware real. |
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

### D-006 — Motor e modelo local (hardware RTX 3050 4 GiB VRAM)
- **Data:** 2026-12-14 · **Status:** Aprovada (estratégia) · Modelo exato pendente de benchmark na Fase 3
- **Pergunta/problema:** Qual runtime local e classe de modelo atendem 4 GiB VRAM e RAM apertada (~11/14 GiB em uso)?
- **Opções consideradas:** (1) Ollama padrão (`keep_alive`) + abstração compatível com `llama-server` + modelo 3B–4B por benchmark; (2) `llama-server` direto; (3) inferência embutida no binário; (4) API externa como padrão.
- **Decisão escolhida:** **Ollama** como motor local padrão (usando `/api/chat` + `keep_alive` para descarregar da VRAM), atrás de interface desacoplada (compatível com `llama-server`), escolhendo modelo 3B–4B (ex.: `qwen2.5:3b`/`qwen3:4b`, `gemma3:4b`, modelo PT/EN ~4B) por benchmark real na Fase 3.
- **Motivo:** `keep_alive` evita manter ~3 GiB de VRAM ocupados o dia todo; modelos 3B–4B Q4_K_M cabem integralmente na RTX 3050 sem transbordar para RAM/swap.
- **Consequências e riscos:** Exige instalação do Ollama pelo usuário antes da Fase 3 e validação real de qualidade em `Melhorar prompt` (operação mais exigente para 3B–4B).

### D-007 / D-008 — Provedores externos gratuitos, consentimento e privacidade
- **Data:** 2026-12-14 · **Status:** Aprovada
- **Pergunta/problema:** Como combinar processamento local com APIs gratuitas sem comprometer privacidade?
- **Opções consideradas:** (1) Local padrão + opt-in manual nas configurações; (2) MVP 100% local-only; (3) Local padrão + notificação interativa perguntando antes de enviar para API externa em caso de falha/indisponibilidade local; (4) API externa como padrão.
- **Decisão escolhida:** Local por padrão e **zero fallback silencioso**; quando o local falhar ou estiver desligado e houver API externa cadastrada, perguntar via notificação interativa com ação explícita antes de enviar (via adaptador OpenAI-compatible, HTTPS obrigatório).
- **Motivo:** Resiliência prática sem jamais enviar dados para fora sem consentimento consciente no momento.
- **Consequências e riscos:** Termos de planos gratuitos variam (ex.: Groq não treina no plano gratuito, enquanto Gemini Free Tier fora de EEA/UK pode usar dados para treino). O app exibirá aviso claro sobre a política do provedor ao cadastrá-lo.
- **Fontes consultadas:** [Groq Terms](https://console.groq.com/docs/terms), [Gemini API Terms](https://ai.google.dev/gemini-api/terms), [OpenRouter Provider Logging](https://openrouter.ai/docs/provider-logging).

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
