# Auditoria Final e Relatório de Entrega — QuickWrite v0.1.0 (Fase 6)

**Data:** 2026-12-28  
**Ambiente verificado:** Ubuntu 26.04.1 LTS (Resolute Raccoon) · GNOME Shell 50.1 (Wayland puro) · `xdg-desktop-portal` 1.21.1 · `xdg-desktop-portal-gnome` 50.0  
**Pacote gerado:** `target/debian/quickwrite_0.1.0_amd64.deb` (**8,0 MB** / 8.352.676 bytes)  
**SHA-256:** `9fe6dad34173fb7ae0c882b554846e4faf3599747f0dde39e8d9063504d7e224`

---

## 1. Suíte automatizada de qualidade

| Verificação | Comando | Resultado |
|---|---|---|
| Formatação Rust | `cargo fmt --all -- --check` | ✅ Passou (0 divergências) |
| Lint estático Rust | `cargo clippy --workspace --all-targets -- -D warnings` | ✅ Passou (0 avisos) |
| Testes Rust (`quickwrite-core`) | `cargo test --workspace` | ✅ **36/36 passaram** (`text`, `config`, `autostart`, `secrets`, `logging`, `platform`, `providers`, `pipeline`, `cases.json`) |
| Testes Rust (`quickwrite-daemon`) | `cargo test --workspace` | ✅ **10/10 passaram** (`orchestrator`, `ipc`, `tray`, `launcher`, `wayland::shortcuts`) |
| Typecheck Frontend | `pnpm typecheck` (`tsc --noEmit`) | ✅ Passou |
| Lint Frontend | `pnpm lint` (`eslint .`) | ✅ Passou |
| Build de produção Frontend | `pnpm build` (`vite build`) | ✅ Passou (`dist/` gerado em 636 ms) |
| Validação `.desktop` | `desktop-file-validate desktop/io.github.marcospaulo12345.QuickWrite.desktop` | ✅ Passou |

---

## 2. Empacotamento e instalação limpa `.deb` (`AC-31`)

- **Script reproduzível:** [`scripts/build-deb.sh`](../scripts/build-deb.sh) com `[profile.release]` (`strip = true`, `lto = "thin"`).
- **Conteúdo verificado (`dpkg-deb -c`):**
  - `/usr/bin/quickwrite` (`0755`, `root:root`, **15 MB** stripped, zero GTK/WebKitGTK)
  - `/usr/bin/quickwrite-settings` (`0755`, `root:root`, **17 MB** stripped, compilado com `--features custom-protocol` e `dist/` embutido)
  - `/usr/share/applications/io.github.marcospaulo12345.QuickWrite.desktop` (`0644`, `Exec=/usr/bin/quickwrite`, `Icon=io.github.marcospaulo12345.QuickWrite`)
  - `/usr/share/icons/hicolor/{32x32,128x128,256x256}/apps/io.github.marcospaulo12345.QuickWrite.png` (`0644`)
  - `DEBIAN/postinst` e `DEBIAN/postrm` (`0755`) atualizando `update-desktop-database` e `gtk-update-icon-cache`.
- **Instalação limpa verificada:**
  - Override de desenvolvimento em `~/.local/share/applications/io.github.marcospaulo12345.QuickWrite.desktop` removido antes da instalação (`NO_DEV_OVERRIDE` confirmado).
  - `sudo apt install ./target/debian/quickwrite_0.1.0_amd64.deb` concluiu sem erros (`dpkg -s quickwrite` → `Status: install ok installed`, `Version: 0.1.0`).
  - Execução de `/usr/bin/quickwrite` sem `sudo` registrou `io.github.marcospaulo12345.QuickWrite` via `/usr/share/applications/`, vinculou os **6/6 atalhos** no `GlobalShortcuts`, iniciou `RemoteDesktop + PortalClipboard` em **8–9 ms** via `restore_token` e abriu `/usr/bin/quickwrite-settings` pelo tray.

---

## 3. Desempenho, memória e WebView sob demanda (`AC-21`, `AC-23`, `AC-24`)

| Métrica | Meta v0.1 | Evidência real medida | Status |
|---|---|---|---|
| **Latência benchmark (18 casos Groq `openai/gpt-oss-120b`)** | Mediana ≤ 3.000 ms · p95 ≤ 5.000 ms | **Mediana 649 ms · p95 880 ms** (18/18 preservação 100%, 0% preâmbulos) | ✅ |
| **Latência real ponta a ponta no pacote instalado** | ≤ 3.000 ms | **617 ms** (`translate-pt-en`, 73 → 57 chars, `outcome="success"`) | ✅ |
| **RAM idle do `/usr/bin/quickwrite` (instalado, portais ativos)** | ≤ 50 MB RSS | **19,0 MB RSS** (`19.488 KB`) | ✅ |
| **RAM pós-uso real e pós-fechamento de Configurações** | ≤ 50 MB RSS | **26,7–27,5 MB RSS** | ✅ |
| **Destruição da WebView ao fechar no `X`** | 0 processos WebKit vivos | `quickwrite-settings` encerrou com `exit status: 0` · **0 processos WebKitGTK vivos** | ✅ |

---

## 4. Auditoria de privacidade, segurança e permissões (`AC-25`–`AC-29`)

- **Chave de API (`AC-28`):** armazenada exclusivamente no GNOME Keyring (`oo7`, chave `provider_api_key`). `grep -iE 'gsk_|api_key|bearer '` sobre `~/.config/quickwrite/config.toml` e todos os arquivos em `~/.local/state/quickwrite/logs/*` retornou **`ZERO_SECRETS_FOUND`**.
- **Zero texto do usuário em disco e logs (`AC-29`):** inspeção de `~/.local/state/quickwrite/logs/quickwrite.log.2026-12-28` e `~/.config/quickwrite/config.toml` confirmou apenas metadados tipados (`operation`, `provider`, `model`, `latency_ms`, `input_chars`, `output_chars`, `outcome`, `error_kind`), retendo 2 arquivos de log (máximo configurado: 5).
- **Permissões restritas:**
  - `~/.local/state/quickwrite/restore_token`: `-rw-------` (`0600`)
  - `/run/user/1000/quickwrite.sock`: `srw-------` (`0600`), removido automaticamente ao encerrar (`SIGTERM` / *Sair*).
- **Bloqueios de segurança (`AC-25`, `AC-26`, `AC-27`):** consentimento único `privacy_acknowledged = true` obrigatório, bloqueio de URL `http://` não-loopback e de credenciais embutidas em URL, zero redirects HTTP e fail-fast (0 retries) validados em testes automatizados e na UI.

---

## 5. Pontos residuais observados (não bloqueantes para v0.1)

- **Persistência de `restore_token` após reboot físico completo:** validada entre reinícios do processo (5–10 ms) e na reconexão automática após queda EIS (6–8 ms); caso o GNOME invalide o token após um reboot ou atualização de portal, o fluxo já solicita a permissão novamente e renova o token automaticamente sem derrubar o daemon.
- **Autostart XDG:** a lógica de criação/remoção e resolução do binário irmão `/usr/bin/quickwrite` está coberta por testes automatizados (`autostart::tests`) e integrada na aba *Comportamento* da UI; no momento da auditoria, o usuário optou por manter `autostart = false` em `config.toml`.

