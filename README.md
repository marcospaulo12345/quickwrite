# QuickWrite (v0.1.0)

Utilitário desktop pessoal e ultraleve para **Ubuntu Linux (GNOME Wayland)** que corrige português, traduz português técnico para inglês e melhora prompts diretamente no lugar da seleção — operado pelo teclado, sem `sudo` em runtime e com proteção determinística de código e URLs.

---

## O que o QuickWrite faz (MVP v0.1)

Três operações estritamente separadas, sem preâmbulos conversacionais:

| Prioridade | Operação | Atalho direto (Apps GUI) | Atalho clipboard (Terminais) | Comportamento |
|---|---|---|---|---|
| **1ª** | **Traduzir PT → EN** | `Super+Alt+T` | `Super+Alt+Shift+T` | Traduz português para inglês técnico natural (prompts, PRs, issues, chats). |
| **2ª** | **Corrigir português** | `Super+Alt+C` | `Super+Alt+Shift+C` | Correção cirúrgica de ortografia, acentuação, pontuação e concordância mantendo o tom natural. |
| **3ª** | **Melhorar prompt** | `Super+Alt+P` | `Super+Alt+Shift+P` | Reorganiza e clarifica o prompt **mantendo o idioma original** (PT→PT ou EN→EN), sem inventar requisitos ou personas. |

### Destaques técnicos
- **Arquitetura de 2 processos (~19 MB RSS em idle):**
  - `/usr/bin/quickwrite`: daemon residente em Rust puro (ícone tray `ksni` via D-Bus + Portais XDG Wayland + orquestrador) — **zero GTK/WebKitGTK** em segundo plano.
  - `/usr/bin/quickwrite-settings`: janela de Configurações sob demanda em **Tauri 2 + React/TypeScript** que encerra totalmente ao fechar no `X`, devolvendo **100%** da memória WebKitGTK/GPU ao sistema.
- **Wayland nativo (GNOME 50 / Ubuntu 26.04):** usa `org.freedesktop.portal.GlobalShortcuts`, `org.freedesktop.portal.RemoteDesktop` (`libei`/`reis` com `restore_token` `0600` e reconexão automática) e `org.freedesktop.portal.Clipboard` (zero roubo de foco e confirmação via `SelectionTransfer`).
- **Modo seguro para Terminais (`ptyxis` / `gnome-terminal` com `claude`/`codex`):** nunca envia `Ctrl+C` (`SIGINT`) nem cola cegamente em terminais. Copie com `Ctrl+Shift+C`, acione `Super+Alt+Shift+T/C/P` (ou o submenu do tray) e cole com `Ctrl+Shift+V`.
- **Proteção determinística de código e URLs (Rust puro, sem `regex`):**
  - Blocos cercados (`` ```...``` `` / `~~~...~~~`) e URLs são mascarados byte a byte antes do envio e restaurados byte a byte; qualquer placeholder corrompido aborta com segurança mantendo o original intacto.
  - Trechos `` `inline code` `` ficam visíveis ao modelo (melhor gramática) e passam por validação determinística pós-resposta.
- **Privacidade e segurança:**
  - Provedor OpenAI-compatible genérico (preset padrão **Groq** com `openai/gpt-oss-120b`, extensível via trait `AiProvider`).
  - Nenhum dado sai da máquina antes do aceite explícito de privacidade (`privacy_acknowledged = true`) e do cadastro da chave de API no **GNOME Keyring** (`oo7`).
  - **HTTPS obrigatório** para qualquer host externo (`http://` permitido apenas em `localhost`/`127.0.0.1`/`[::1]`); política fail-fast (0 retries automáticos).
  - Zero histórico de textos em disco; logs em `~/.local/state/quickwrite/logs/` (rotação diária, máx. 5 arquivos) gravam exclusivamente metadados tipados.

---

## Requisitos

- **Sistema operacional:** Ubuntu 26.04 LTS com sessão **GNOME 50 Wayland** (`xdg-desktop-portal`, `xdg-desktop-portal-gnome`, `gnome-keyring`).
- **Conta/Chave de API OpenAI-compatible:** por exemplo [Groq](https://console.groq.com/keys) (plano gratuito sem treino com prompts nos termos atuais) ou OpenRouter.

---

## Instalação via `.deb`

### 1. Gerar o pacote localmente
Pré-requisitos de build: toolchain Rust (`cargo`/`rustc`), `pnpm`, `dpkg-deb`, `desktop-file-validate` e bibliotecas de desenvolvimento GTK3/WebKit2GTK/OpenSSL.

```bash
./scripts/build-deb.sh
```

O pacote será gerado em `target/debian/quickwrite_0.1.0_amd64.deb` (~8 MB).

### 2. Instalar no Ubuntu 26.04
```bash
sudo apt install ./target/debian/quickwrite_0.1.0_amd64.deb
```

Para desinstalar:
```bash
sudo apt remove quickwrite
```

---

## Primeiro uso e configuração

1. Inicie o **QuickWrite** pelo menu de aplicativos do GNOME (ou rodando `quickwrite` no terminal, sem `sudo`).
2. Na primeira execução, aprove as permissões dos Portais XDG do GNOME (`GlobalShortcuts` e `RemoteDesktop`/`Clipboard`). O `restore_token` será salvo em `~/.local/state/quickwrite/restore_token` (`0600`) para reconexão silenciosa nas próximas vezes.
3. Clique no ícone **`Q`** na barra superior → **Abrir Configurações**:
   - Na aba **Provedor IA**, escolha o preset (**Groq**, **OpenRouter** ou **Personalizado**), salve sua chave de API no **GNOME Keyring**, clique em **Carregar modelos** / **Testar conexão**, marque o aviso de privacidade e clique em **Salvar alterações**.
   - Na aba **Atalhos**, visualize os 6 atalhos ativos ou abra as Configurações de Teclado do GNOME para personalizá-los.
   - Na aba **Comportamento**, ajuste limite de caracteres, timeouts, restauração do clipboard e **Autostart XDG** (`~/.config/autostart/io.github.marcospaulo12345.QuickWrite.desktop`).
4. Feche a janela de Configurações no **`X`** — o processo de interface encerra completamente enquanto o daemon leve continua na barra superior.

---

## Desenvolvimento e testes

```bash
# Formatação, lint e testes do workspace Rust (quickwrite-core + quickwrite-daemon + src-tauri)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Checagens e build de produção do frontend (React + TypeScript + Vite)
pnpm typecheck
pnpm lint
pnpm build

# Benchmark real de 18 casos (usa chave do GNOME Keyring ou QUICKWRITE_API_KEY)
cargo run -p quickwrite-core --example benchmark -- --list-models
cargo run -p quickwrite-core --example benchmark -- --delay-ms 6200
```

---

## Documentação do projeto

- [Briefing do Produto](docs/PRODUCT_BRIEF.md)
- [Arquitetura](docs/ARCHITECTURE.md)
- [Registro de Decisões](docs/DECISIONS.md)
- [Roadmap](docs/ROADMAP.md)
- [Critérios de Aceitação](docs/ACCEPTANCE_CRITERIA.md)
- [Riscos e Mitigações](docs/RISKS.md)
- [Relatório Técnico — Fase 1 (Wayland)](docs/PHASE1_REPORT.md)
- [Benchmark Real — Fase 3 (Groq)](docs/PHASE3_BENCHMARK.md)
- [Auditoria Final — Fase 6 (v0.1.0)](docs/PHASE6_AUDIT.md)
