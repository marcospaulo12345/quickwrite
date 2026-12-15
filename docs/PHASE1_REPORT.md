# Relatório Técnico — Fase 1 (Prova de Viabilidade Ubuntu 26.04 / GNOME 50 Wayland)

**Data:** 2026-12-15  
**Ambiente testado:** Ubuntu 26.04.1 LTS (Resolute Raccoon) · GNOME Shell 50.1 (Wayland puro) · `xdg-desktop-portal` 1.21.1 · `xdg-desktop-portal-gnome` 50.0 · `libei1`/`libeis1` 1.5.0 · `rustc` 1.100.1  
**App ID testado:** `io.github.marcospaulo12345.QuickWrite` (com `.desktop` em `~/.local/share/applications/`)  
**Artefato da prova:** `poc/wayland-probe/` (Rust puro, sem Tauri, sem `sudo`, 11/11 testes unitários passando, `cargo clippy -- -D warnings` e `cargo fmt --check` limpos).

---

## 1. Veredito Go / No-Go

- **Portais XDG oficiais (`GlobalShortcuts` + `RemoteDesktop`/`libei` + `Clipboard`): ✅ APROVADO (GO) — Plano B (`ydotool`) NÃO necessário.**
  - Atalhos globais, injeção de teclado (`Ctrl+C`/`Ctrl+V`) e leitura/escrita de clipboard sem roubar foco funcionaram ponta a ponta em **IDE (Antigravity)** e **navegador**, sem `sudo`, sem regra `udev` e com inicialização em **4–6 ms** via `restore_token`.
- **Detecção de janela ativa/terminal via AT-SPI2: ❌ REJEITADO no padrão do Ubuntu (`toolkit-accessibility = false`) → Fecha [D-012](DECISIONS.md) no modo explícito de clipboard para Terminais.**

---

## 2. Resultados reais por critério da Fase 1

| Critério | Status | Evidência real medida na máquina |
|---|---|---|
| **P1-AC-01 (Build, lint e testes)** | ✅ Passou | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**11 passed, 0 failed**) e `desktop-file-validate` (`DESKTOP_VALID`). Zero `sudo`, zero pacotes `apt` extras. |
| **P1-AC-02 (`GlobalShortcuts`)** | ✅ Passou | `ashpd::register_host_app("io.github.marcospaulo12345.QuickWrite")` via `org.freedesktop.host.portal.Registry` + `.desktop` funcionou. Portal v1 registrou e disparou `Activated` + `Deactivated` para os 3 atalhos (`<Alt><Super>t`, `<Alt><Super>c`, `<Alt><Super>p`). |
| **P1-AC-03 (`RemoteDesktop` + `libei` + `restore_token`)** | ✅ Passou | Portal v2 iniciou em **3–6 ms** com `had_saved_token=true`, `granted_devices=DeviceType(1)`, `clipboard_enabled=true`, `returned_restore_token=true`. Teclado virtual EIS (`quickwrite-phase1-probe virtual keyboard` no `"mutter default seat"`) injetou `Ctrl+C` e `Ctrl+V` com sucesso no **Antigravity** e no **navegador**. *(Indicador nativo do GNOME observado na barra superior — dentro da régua Go/No-Go aprovada.)* |
| **P1-AC-04 (Clipboard e restauração sem race condition)** | ✅ Passou | Com `org.freedesktop.portal.Clipboard` (v1), a captura levou **47–48 ms**, a transferência de colagem confirmada pelo app alvo (`SelectionTransfer`, `target_app_read_transfer=true`) levou **46–48 ms**, e o ciclo completo com restauração do clipboard anterior fechou em **211–217 ms**. Na execução consecutiva seguinte, o clipboard restaurado (`17 chars`) permaneceu intacto via `session_is_owner=true`. |
| **P1-AC-05 (Seleção vazia sem falso positivo)** | ✅ Passou | Acionamento sem texto selecionado no navegador retornou `NO SELECTION detected (no SelectionOwnerChanged after 423 ms | diag_text_changed=false) | previous clipboard untouched`, preservando `CLIPBOARD_INICIAL` (17 chars) sem alterar o campo de texto. |
| **P1-AC-06 (Sonda AT-SPI2 / Terminais)** | ✅ Concluído (AT-SPI2 descartado) | Com `toolkit-accessibility = false` (padrão do Ubuntu), o barramento `/run/user/1000/at-spi/bus` respondeu apenas `gnome-shell ("Main stage")` e `Google Chrome` fixos durante 8s, **não** detectando alternância para Antigravity nem `ptyxis`. Além disso, um teste acidental de `e2e-probe` com foco no terminal confirmou ao vivo a entrega de `^C` (`SIGINT`). Confirma definitivamente o modo explícito de clipboard ([D-012](DECISIONS.md)). |
| **P1-AC-07 (Notificações interativas)** | ✅ Passou | `wayland-probe notify-action` exibiu botões **[Enviar via nuvem]** e **[Cancelar]** no GNOME 50 e entregou o callback `[notify] callback received action_id = "send_cloud"` ao clicar. |
| **P1-AC-08 (Relatório e docs)** | ✅ Passou | Este relatório + atualização de `ARCHITECTURE.md`, `DECISIONS.md`, `RISKS.md` e `ROADMAP.md`. |

---

## 3. Descobertas técnicas críticas (lições obrigatórias para a Fase 2)

A prova técnica revelou **6 armadilhas reais do GNOME 50 Wayland** que teriam quebrado uma implementação ingênua se descobertas só na Fase 4:

1. **`wl-copy` / `wl-paste` roubam foco no GNOME Mutter (e `wl-copy` trava se `stderr` for piped):**
   - Como o Mutter não implementa `wlr-data-control`, `wl-copy` e `wl-paste` criam uma superfície popup invisível por ~25 ms para obter um serial de foco Wayland — o que **tira o foco do Antigravity/navegador** exatamente antes de injetar `Ctrl+C`, fazendo a cópia falhar.
   - **Solução comprovada:** usar **`org.freedesktop.portal.Clipboard`** acoplado à mesma sessão `RemoteDesktop` (feature `clipboard` do `ashpd`). Resultado: **zero roubo de foco**, detecção baseada em evento (`SelectionOwnerChanged`) e confirmação exata de colagem (`SelectionTransfer`), dispensando `wl-clipboard` no fluxo principal.
   - **Lição extra:** quando `wl-copy` for usado em qualquer fallback/CLI, `stdout`/`stderr` **precisam** ser `Stdio::null()`, caso contrário o processo filho em background herda o pipe e causa deadlock.

2. **Rastreamento obrigatório de `serial` e `depressed_mods` no `libei` (Mutter):**
   - Cada vez que o usuário pressiona/solta `Alt+Super+T`, o Mutter emite `ei_keyboard.modifiers` incrementando o `serial` do servidor (observado saltando de `2 → 7 → 9 → 11 → 17 → 25 → 27`).
   - Enviar `start_emulating`/`frame` com o `serial` inicial desatualizado faz o Mutter **descartar silenciosamente** os eventos de teclado.
   - **Solução comprovada:** manter task em background lendo todos os eventos do socket EIS para: (a) responder `Ping`, (b) atualizar `AtomicU32` de `latest_serial`, e (c) rastrear `depressed_mods` para só injetar `Ctrl+C` quando `depressed_mods == 0` (após `Deactivated` do atalho). Timestamps de `frame` devem usar `CLOCK_MONOTONIC` em microssegundos.

3. **Bug de lost-wakeup no `reis 0.6.1` (`EiEventStream::poll_next`):**
   - No `reis 0.6.1`, `EiEventStream::poll_next` chama `guard.clear_ready()` e devolve `Poll::Pending` quando `Backend::read()` retorna `Ok(0)` (`WouldBlock`), sem re-registrar o waker no `AsyncFd` do Tokio — causando timeout intermitente após `SeatAdded`.
   - **Solução comprovada:** loop próprio de ~20 linhas sobre `tokio::io::unix::AsyncFd<ei::Context>` + `EiHandshaker` + `EiEventConverter`, eliminando 100% dos travamentos.

4. **Leitura de clipboard próprio (`session_is_owner = true`):**
   - Após restaurarmos o clipboard anterior via `PortalClipboard::SetSelection`, nossa própria sessão se torna dona da seleção. Numa invocação consecutiva, `SelectionRead` sobre a própria seleção pode retornar vazio.
   - **Solução comprovada:** rastrear `session_is_owner` (via `SelectionOwnerChanged`) e ler diretamente do buffer em RAM (`owned_payload`) quando nossa sessão for a dona atual.

5. **Registro obrigatório de host app no `xdg-desktop-portal` 1.21:**
   - Apps não-Flatpak precisam chamar `ashpd::register_host_app(AppID)` (`org.freedesktop.host.portal.Registry`) antes de abrir `GlobalShortcuts` ou `RemoteDesktop`, com arquivo `.desktop` correspondente ao App ID.
   - Nota de crate: no `ashpd 0.14.3`, habilitar `remote_desktop` sem default features requer também a feature `screencast` (import interno `super::screencast::Stream`).

6. **AT-SPI2 no Ubuntu 26.04 padrão:**
   - `zbus` requer `CacheProperties::No` ao consultar `at-spi2-registryd` (que não suporta `Properties.GetAll`).
   - Mesmo com proxy corrigido, com `toolkit-accessibility = false` o AT-SPI2 não reporta Antigravity nem `ptyxis`. Portanto, **não** ativaremos acessibilidade global nem usaremos AT-SPI2 no MVP v0.1.

---

## 4. Pontos menores a observar nas próximas fases

- **Persistência do `restore_token` após reboot completo do sistema:** validado entre reinícios do processo (4–6 ms, sem diálogo); reconfirmar comportamento após reinício completo da sessão/máquina durante a Fase 2/6.
- **Comportamento de `BindShortcuts` / `ListShortcuts` entre reinícios:** na Fase 1, `ListShortcuts` na sessão nova levou à chamada de `BindShortcuts`; na Fase 2, validar com precisão se o `xdg-desktop-portal-gnome` 50 reexibe algum diálogo ou reaproveita bindings silenciosamente quando os mesmos IDs são enviados.
- **Apps de chat desktop:** validados IDE (Antigravity) e navegador na Fase 1; validar app de chat desktop/web na matriz da Fase 4/6.
- **Desenho do modo explícito de clipboard para Terminais ([D-012](DECISIONS.md)):** definir na Fase 2/4 se o acionamento para clipboard explícito será via menu do tray + atalhos dedicados opcionais (ex.: `Super+Alt+Shift+T/C/P`) no mesmo `GlobalShortcuts` portal.

