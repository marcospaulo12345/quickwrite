# Riscos, mitigações e questões abertas — QuickWrite

**Status:** Atualizado na entrega final **v0.1.0 (Fase 6)** em 2026-12-28 ([PHASE6_AUDIT.md](PHASE6_AUDIT.md)). Todos os riscos críticos do MVP mitigados e verificados no pacote `.deb` instalado.

---

## 1. Matriz de riscos

| ID | Risco | Probabilidade | Impacto | Mitigação planejada | Contingência (Plano B) |
|---|---|---|---|---|---|
| **R-01** | **`RemoteDesktop` portal (`restore_token`) ou injeção via `libei` falhar no GNOME 50** | Baixa *(mitigado na Fase 1)* | Alto | **Validado na Fase 1:** sessão inicia em 4–6 ms via `restore_token`; resolvido bug de lost-wakeup do `reis 0.6.1` com loop próprio em `AsyncFd<ei::Context>` e rastreamento de `latest_serial` + `depressed_mods` do Mutter. Reconfirmar comportamento de `restore_token` após reboot completo na Fase 2/6. | Caso ocorra regressão futura do portal, arquitetura desacoplada por trait `InputBackend` ainda permite backend alternativo (`ydotool`) mediante aprovação. |
| **R-02** | **Detecção automática de janela ativa / terminal / troca de foco via AT-SPI2 ser instável no Wayland** | Confirmado *(fechado na Fase 1)* | Alto | **Comprovado na Fase 1:** com `toolkit-accessibility = false`, AT-SPI2 não detectou Antigravity nem `ptyxis`. **Mitigação adotada ([D-012](DECISIONS.md)):** não usar AT-SPI2; usar modo explícito de clipboard para Terminais. Para troca de foco durante inferência de 2–4s, manter alerta/UX clara e botão de recuperação em RAM. | Extensão mínima do GNOME Shell fica avaliada apenas pós-MVP (v0.2+) se o usuário sentir necessidade de detecção automática de foco. |
| **R-03** | **Race condition na restauração do clipboard ou roubo de foco (`wl-copy`)** | Baixa *(mitigado na Fase 1)* | Médio | **Resolvido na Fase 1:** substituído `wl-clipboard` por **`org.freedesktop.portal.Clipboard`** (zero roubo de foco, confirmação de colagem via `SelectionTransfer` em ~47 ms + buffer próprio em RAM para `session_is_owner=true`). | Permitir desativar restauração automática do clipboard via config caso algum app específico apresente atraso incomum após `SelectionTransfer`. |
| **R-04** | **Falso positivo/negativo ao detectar "sem texto selecionado"** | Baixa *(mitigado na Fase 1)* | Médio | **Validado na Fase 1:** com `org.freedesktop.portal.Clipboard`, ausência de `SelectionOwnerChanged` após `Ctrl+C` (timeout ~350–400 ms) detecta seleção vazia sem tocar no clipboard e preservando o conteúdo anterior intacto. | Timeout de captura configurável em `config.toml` se algum app Electron pesado demorar mais que 350 ms para emitir `SelectionOwnerChanged`. |
| **R-05** | **Qualidade insuficiente, preâmbulos ou truncamento em modelos de reasoning** | Baixa *(mitigado na Fase 3)* | Médio | **Validado na Fase 3 ([PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)):** prompts com delimitação `<text>...</text>` + mascaramento determinístico + verificação de `` `inline code` `` atingiram **18/18 (100%) e 0% preâmbulos** em `openai/gpt-oss-120b` e `qwen/qwen3.8-27b`. Truncamentos (`finish_reason: length`) observados em `openai/gpt-oss-20b` (2/18) são bloqueados fail-fast. | Trocar o modelo em `config.toml` / Configurações (ex.: alternar entre `openai/gpt-oss-120b` e `qwen/qwen3.8-27b`) sem alterar código. |
| **R-06** | **Pressão de RAM/VRAM (máquina com ~11/14 GiB usados + 4 GiB VRAM)** | Baixa *(validado nas Fases 2, 3 e 4)* | Alto | **RAM do app (Fases 2 e 4):** daemon `quickwrite` com todos os portais Wayland (`GlobalShortcuts`, `RemoteDesktop`/`libei`, `PortalClipboard`), tray `ksni`, `oo7` e `reqwest`/`native-tls` mediu **18,5 MB RSS no boot e 26,7 MB RSS pós-uso real na Groq** (meta ≤ 50 MB; zero GTK/WebKit). **VRAM/RAM de inferência (Fase 3):** modo API-only eliminou 100% do uso local de VRAM/RAM de LLM. | Reconfirmar RSS no pacote `.deb` instalado na Fase 6. |
| **R-07** | **Vazamento de privacidade em APIs externas (treino de modelo ou envio antes de consentir)** | Baixa (com controles) | Alto | Bloqueio estrito antes de `privacy_acknowledged = true` e chave no GNOME Keyring; HTTPS obrigatório para externos; zero redirects HTTP; bloqueio de credenciais em URL; aviso explícito sobre termos do provedor (Groq não treina no plano gratuito). | Usuário pode trocar para outro provedor com retenção zero (ex.: OpenRouter ZDR) ou reintroduzir motor local futuramente via trait `AiProvider`. |
| **R-08** | **Mudança de rate limits (`429`), cotas diárias (RPD) ou descontinuação de modelos gratuitos** | Alta *(observado na Fase 3: Llama 3.3/3.1 removidos do free tier Groq)* | Médio | Adaptador genérico OpenAI-compatible (sem acoplamento a fornecedor/modelo fixo), tratamento fail-fast de `404` e `429` (com `Retry-After`) e comando `--list-models` para descobrir modelos ativos. | Trocar `base_url`/`model`/chave nas Configurações para outro modelo ativo (ex.: `qwen/qwen3.8-27b`) ou outro provedor OpenAI-compatible (ex.: OpenRouter). |
| **R-09** | **Acoplamento do `.desktop` / App ID no `GlobalShortcuts` portal em modo dev vs. `.deb`** | Baixa *(validado na Fase 1)* | Médio | **Validado na Fase 1:** `io.github.marcospaulo12345.QuickWrite.desktop` em `~/.local/share/applications/` + `ashpd::register_host_app` funcionou no GNOME 50. Na Fase 2, validar comportamento de `ListShortcuts`/`BindShortcuts` entre reinícios para evitar diálogo desnecessário de atalhos. | Documentar script/make target de instalação do `.desktop` de dev e conferir `.desktop` em `/usr/share/applications/` no `.deb`. |
| **R-10** | **Vazamento de texto ou chaves em logs/crash dumps** | Baixa | Alto | Logger estruturado que aceita apenas metadados tipados (sem campos de payload), revisão de código obrigatória e teste automatizado/auditoria na Fase 6 (AC-28, AC-29). | Redigir/mascarar automaticamente qualquer string sensível caso bibliotecas HTTP retornem corpo de erro. |

---

## 2. Questões técnicas abertas (a resolver empiricamente antes de codificar features)

### Resolvidas na Fase 1 (2026-12-15 — ver [PHASE1_REPORT.md](PHASE1_REPORT.md))
1. **Persistência do `RemoteDesktop` portal:** ✅ resolvido — `restore_token` restaurou a sessão com Teclado + Clipboard em **4–6 ms** entre reinícios do processo. *(Ponto residual: reconfirmar após reboot completo na Fase 2/6.)*
2. **Injeção de teclas (`libei`/`reis`):** ✅ resolvido — funcionando em Antigravity e navegador após implementar loop próprio em `AsyncFd<ei::Context>` (contornando bug do `reis 0.6.1`) e rastreamento de `serial` + `depressed_mods` do Mutter.
3. **Detecção de seleção vazia e clipboard:** ✅ resolvido — `org.freedesktop.portal.Clipboard` eliminou roubo de foco do `wl-copy`/`wl-paste`, capturou em ~47 ms, confirmou colagem via `SelectionTransfer` em ~47 ms e detectou seleção vazia sem falso positivo preservando clipboard intacto.
4. **Detecção de terminal e troca de foco (AT-SPI2):** ✅ fechado — AT-SPI2 não detectou Antigravity nem `ptyxis` com `toolkit-accessibility = false`; formalizado o modo explícito de clipboard ([D-012](DECISIONS.md)).
5. **Notificações com ações:** ✅ resolvido — GNOME Shell 50 entregou `action_id = "send_cloud"` ao clicar no botão da notificação.

### Resolvidas na Fase 2 (2026-12-15)
7. **Memória RSS em idle com Tauri 2:** ✅ resolvido — processo único Tauri 2 reteve 270 MB pós-fechamento (`WebKitNetworkProcess` + NVIDIA EGL); a separação aprovada em daemon Rust puro (`ksni`) + subprocesso `quickwrite-settings` atingiu **17,5 MB RSS no boot e 17,6 MB após fechar Configurações** (0 processos WebKit residuais, bem abaixo da meta de 50 MB).

### Resolvidas na Fase 3 (2026-12-28 — ver [PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md))
8. **Escolha do motor e modelo padrão (D-006):** ✅ resolvido — pivot aprovado para modo API-only (Groq via `OpenAiCompatProvider`). Benchmark real de 18 casos (54 chamadas) comprovou `openai/gpt-oss-120b` (18/18, 0% preâmbulos, **649 ms p50 / 880 ms p95**, melhor PT-BR) como candidato recomendado padrão e `qwen/qwen3.8-27b` (18/18, **388 ms p50 / 681 ms p95**) como alternativa ultrarrápida.
9. **Preservação de `` `inline code` ``:** ✅ resolvido — manter `` `inline code` `` visível para o modelo (melhor concordância/contexto) combinado com verificação determinística CommonMark pós-resposta atingiu **100% de preservação (18/18)** nos dois modelos finalistas, sem falsos positivos.

### Resolvidas na Fase 4 (2026-12-28)
6. **Reutilização de bindings no `GlobalShortcuts`, reconexão EIS e RSS real em runtime:** ✅ resolvido — na reinicialização do daemon `quickwrite`, os **6 atalhos** (3 diretos + 3 de clipboard) foram vinculados silenciosamente em 142 ms sem diálogo repetitivo; uma desconexão real do socket EIS (`reason=Disconnected`) disparou **reconexão automática transparente via `restore_token` em 6 ms** na operação seguinte; e o daemon com `reqwest`/`native-tls` + todos os portais ativos mediu **18,5 MB RSS no boot e 26,7 MB pós-uso** (bem abaixo de 50 MB).

### Resolvidas na Fase 5 (2026-12-28)
- **WebView sob demanda com UI completa e `custom-protocol`:** ✅ validado — compilar `quickwrite-settings` com `--features custom-protocol` embute o bundle `dist/` (sem depender de `localhost:1420`); ao fechar no `X`, o subprocesso encerra com status 0 (**0 processos WebKitGTK vivos**) e o daemon permanece em **27,5 MB RSS**.
- **Leitura de pipes `O_NONBLOCK` no `PortalClipboard` (`os error 11`):** ✅ corrigido — `SelectionRead` e `SelectionWrite` agora tratam `ErrorKind::WouldBlock` com backoff curto de 4 ms dentro do timeout de 2 s.

### Resolvidas na Fase 6 (2026-12-28 — ver [PHASE6_AUDIT.md](PHASE6_AUDIT.md))
- **Empacotamento `.deb` de 2 processos e `.desktop` reverse-DNS:** ✅ resolvido — `scripts/build-deb.sh` (`dpkg-deb --root-owner-group`) gera `quickwrite_0.1.0_amd64.deb` (8,0 MB) instalando `/usr/bin/quickwrite`, `/usr/bin/quickwrite-settings` (`custom-protocol`), `/usr/share/applications/io.github.marcospaulo12345.QuickWrite.desktop` único validado e ícones `hicolor`. Instalação limpa validada sem override em `~/.local/share/applications/`, medindo **19,0 MB RSS idle** no `/usr/bin/quickwrite` stripped.

### Pontos de observação contínua pós-v0.1
- **Persistência de `restore_token` após reboot físico completo:** validada entre reinícios do processo (5–10 ms) e em reconexão automática após desconexão EIS (6–8 ms); caso o GNOME invalide o token após reboot ou atualização de portal, o fluxo renova o token automaticamente.

---

## 3. Referências oficiais consultadas na descoberta

- Freedesktop / XDG Desktop Portal — `GlobalShortcuts`: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
- Freedesktop / XDG Desktop Portal — `RemoteDesktop`: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html
- Freedesktop / XDG Desktop Portal — `Clipboard`: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html
- Freedesktop / XDG Desktop Portal — `host.portal.Registry`: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html
- Rust `ashpd` crate (XDG Portals): https://docs.rs/ashpd/latest/ashpd/
- Ollama OpenAI Compatibility & API: https://github.com/ollama/ollama/blob/main/docs/openai.md
- `llama.cpp` `llama-server` documentation: https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
- Groq Services Agreement & Data Policies: https://console.groq.com/docs/terms
- Gemini API Additional Terms of Service: https://ai.google.dev/gemini-api/terms
- OpenRouter Provider Data Retention Policies: https://openrouter.ai/docs/provider-logging

