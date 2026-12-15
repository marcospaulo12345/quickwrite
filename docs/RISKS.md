# Riscos, mitigações e questões abertas — QuickWrite

**Status:** Atualizado após a **Fase 1** (2026-12-15; ver evidências em [PHASE1_REPORT.md](PHASE1_REPORT.md)). Revisar novamente ao final da Fase 3.

---

## 1. Matriz de riscos

| ID | Risco | Probabilidade | Impacto | Mitigação planejada | Contingência (Plano B) |
|---|---|---|---|---|---|
| **R-01** | **`RemoteDesktop` portal (`restore_token`) ou injeção via `libei` falhar no GNOME 50** | Baixa *(mitigado na Fase 1)* | Alto | **Validado na Fase 1:** sessão inicia em 4–6 ms via `restore_token`; resolvido bug de lost-wakeup do `reis 0.6.1` com loop próprio em `AsyncFd<ei::Context>` e rastreamento de `latest_serial` + `depressed_mods` do Mutter. Reconfirmar comportamento de `restore_token` após reboot completo na Fase 2/6. | Caso ocorra regressão futura do portal, arquitetura desacoplada por trait `InputBackend` ainda permite backend alternativo (`ydotool`) mediante aprovação. |
| **R-02** | **Detecção automática de janela ativa / terminal / troca de foco via AT-SPI2 ser instável no Wayland** | Confirmado *(fechado na Fase 1)* | Alto | **Comprovado na Fase 1:** com `toolkit-accessibility = false`, AT-SPI2 não detectou Antigravity nem `ptyxis`. **Mitigação adotada ([D-012](DECISIONS.md)):** não usar AT-SPI2; usar modo explícito de clipboard para Terminais. Para troca de foco durante inferência de 2–4s, manter alerta/UX clara e botão de recuperação em RAM. | Extensão mínima do GNOME Shell fica avaliada apenas pós-MVP (v0.2+) se o usuário sentir necessidade de detecção automática de foco. |
| **R-03** | **Race condition na restauração do clipboard ou roubo de foco (`wl-copy`)** | Baixa *(mitigado na Fase 1)* | Médio | **Resolvido na Fase 1:** substituído `wl-clipboard` por **`org.freedesktop.portal.Clipboard`** (zero roubo de foco, confirmação de colagem via `SelectionTransfer` em ~47 ms + buffer próprio em RAM para `session_is_owner=true`). | Permitir desativar restauração automática do clipboard via config caso algum app específico apresente atraso incomum após `SelectionTransfer`. |
| **R-04** | **Falso positivo/negativo ao detectar "sem texto selecionado"** | Baixa *(mitigado na Fase 1)* | Médio | **Validado na Fase 1:** com `org.freedesktop.portal.Clipboard`, ausência de `SelectionOwnerChanged` após `Ctrl+C` (timeout ~350–400 ms) detecta seleção vazia sem tocar no clipboard e preservando o conteúdo anterior intacto. | Timeout de captura configurável em `config.toml` se algum app Electron pesado demorar mais que 350 ms para emitir `SelectionOwnerChanged`. |
| **R-05** | **Qualidade insuficiente de modelos 3B–4B em `Melhorar prompt` (alucinar requisitos ou inflar texto)** | Média | Médio | Benchmark real na **Fase 3** com ≥ 15 casos; prompts de sistema estritos com exemplos concisos; mascaramento determinístico de código/URLs. | Testar múltiplos candidatos 3B–4B (`qwen2.5:3b`/`qwen3:4b`, `gemma3:4b`, PT/EN ~4B) e permitir uso opcional sob demanda de API externa gratuita (ex.: Groq) quando usuário desejar. |
| **R-06** | **Pressão de RAM/VRAM (máquina com ~11/14 GiB usados + 4 GiB VRAM)** | Alta | Alto | Usar exclusivamente modelos 3B–4B Q4_K_M (~2–3 GiB VRAM); ativar `keep_alive` no Ollama para descarregar VRAM quando ocioso; destruir WebView Tauri ao fechar Configurações (meta ≤ 50 MB idle). | Reduzir janela de contexto (`num_ctx`) no Ollama (ex.: 2048–4096 tokens) e `keep_alive` mais curto (ex.: `2m`), garantindo que o modelo nunca transborde para RAM/swap. |
| **R-07** | **Vazamento de privacidade em APIs externas gratuitas (treino de modelo ou envio acidental)** | Baixa (com controles) | Alto | Local/offline por padrão; **zero fallback silencioso** (consentimento explícito via notificação); HTTPS obrigatório; aviso claro sobre termos do provedor (ex.: Gemini Free Tier pode treinar fora de EEA/UK; Groq não treina no plano gratuito). | Usuário pode manter provedor externo desabilitado (`enabled = false`), operando 100% offline. |
| **R-08** | **Mudança de rate limits ou descontinuação de tiers gratuitos de APIs** | Alta | Baixo | Adaptador genérico OpenAI-compatible (sem dependência de um único fornecedor) e modelo local como motor principal. | Trocar URL/modelo/chave nas Configurações para outro provedor OpenAI-compatible sem alterar código. |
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

### A observar na Fase 2 (Fundação Tauri 2)
6. **Reutilização de bindings no `GlobalShortcuts` entre reinícios:** confirmar na Fase 2 se `ListShortcuts` / `BindShortcuts` no `xdg-desktop-portal-gnome` 50 evita reexibir diálogo ao reiniciar o app Tauri.
7. **Memória RSS em idle com Tauri 2:** validar empiricamente na Fase 2 que destruir a janela WebView de Configurações mantém o processo Rust + tray em **≤ 50 MB RSS**.

### A resolver na Fase 3 (Benchmark local na RTX 3050 4 GiB)
8. **Escolha do modelo padrão (D-006):** entre `qwen2.5:3b`, `qwen3:4b`, `gemma3:4b` e modelos especializados PT-BR/EN (~4B), qual entrega o melhor equilíbrio entre latência (mediana ≤ 3 s), uso de VRAM (≤ 3,2 GiB sem spill para RAM) e fidelidade nas 3 operações?
9. **Preservação de `` `inline code` ``:** reforço de prompt + verificação pós-resposta é suficiente no modelo vencedor, ou `` `inline code` `` também precisa de mascaramento determinístico opcional?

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

