# QuickWrite — Arquitetura (MVP v0.1)

**Status:** Arquitetura consolidada após descoberta (`/grill-me` em 2026-12-14), **validada na Fase 1** (Wayland/GNOME 50 em 2026-12-15; [PHASE1_REPORT.md](PHASE1_REPORT.md)), **refinada/validada na Fase 2** (workspace de 2 processos em 2026-12-15, **17,6 MB RSS** em idle) e **atualizada na Fase 3** (2026-12-28: modo API-only via `OpenAiCompatProvider` + pipeline determinístico validado em [PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)).

---

## 1. Visão geral

O QuickWrite é estruturado como um **Cargo Workspace de 3 crates com arquitetura de 2 processos no mesmo pacote `.deb`**, garantindo consumo ultrabaixo em segundo plano (**17,5–17,6 MB RSS medidos em idle**, meta ≤ 50 MB):

1. **`crates/quickwrite-core` (lib compartilhada):** configuração XDG não destrutiva, validação HTTPS/loopback, GNOME Keyring (`oo7`), logs sanitizados com rotação, contratos de plataforma/IA/texto (zero GTK/WebKit).
2. **`crates/quickwrite-daemon` (binário residente `quickwrite`):** processo Rust puro (linka apenas `libc`/`libm`/`libgcc_s`) responsável pelo tray (`ksni` StatusNotifierItem via D-Bus), instância única via Unix socket (`$XDG_RUNTIME_DIR/quickwrite.sock`), Portais XDG e núcleo de execução.
3. **`src-tauri/` (binário sob demanda `quickwrite-settings`):** janela de Configurações em **Tauri 2 + React + TypeScript** lançada pelo daemon sob demanda e **encerrada por completo (`exit(0)`)** ao fechar no `X`, permitindo que o kernel Linux libere **100%** do WebKitGTK (`WebKitWebProcess`, `WebKitNetworkProcess`) e do contexto NVIDIA EGL.

```mermaid
flowchart TB
    User["Usuário (Teclado)"] -->|Atalho global| PortalGS["GNOME 50 / xdg-desktop-portal\n(GlobalShortcuts)"]
    PortalGS -->|Sinal Activated via D-Bus| Core["Orquestrador (Rust)"]

    subgraph Daemon["quickwrite (Daemon Rust puro — ~17,6 MB RSS idle)"]
        Tray["Tray D-Bus (ksni)\n(Status + Menu)"]
        Ipc["Instância Única\n(Unix Socket 0600)"]
        Core
        Mask["Pré/Pós-processador\n(Máscara ``` e URLs + Validação)"]
        Router["Roteador de Provedores IA\n(Trait AiProvider)"]
        Cfg["quickwrite-core\nConfig TOML + Keyring (oo7) + Logs"]
    end

    subgraph SettingsProc["quickwrite-settings (Subprocesso Tauri 2 + React/TS — sob demanda)"]
        Win["Janela Configurações\n(Encerra ao fechar no X → 0 MB RAM)"]
    end

    Tray -->|spawn subprocesso| Win
    Ipc -->|2ª instância abre Config| Win
    Win -->|Tauri IPC + quickwrite-core| Cfg
    Core --> Mask
    Core --> Router
    Core --> Cfg

    Core -->|Injeção Ctrl+C / Ctrl+V| PortalRD["xdg-desktop-portal\n(RemoteDesktop + libei / restore_token)"]
    Core -->|Leitura/Escrita Zero-Focus-Steal| Clip["xdg-desktop-portal\n(org.freedesktop.portal.Clipboard)"]
    Core -->|Notificações + Ação Consentimento| Notif["org.freedesktop.Notifications"]

    Router -->|HTTPS obrigatório + Bearer Keyring| Cloud["API OpenAI-compatible\n(ex.: Groq / OpenRouter)"]
    Router -.->|Extensível pós-MVP via trait AiProvider| FutureLocal["Motor Local Futuro\n(ex.: Ollama / llama-server)"]
```

---

## 2. Componentes e responsabilidades

| Componente | Tecnologia / Crates previstas | Responsabilidade |
|---|---|---|
| **Orquestrador de Fluxo** | Rust (`tokio`) | Máquina de estados de uma operação (`Idle → Capturing → Masking → Inferring → Applying → Restoring`), controle de concorrência (lock de execução única), timeout, cancelamento e armazenamento temporário do último texto original em RAM. |
| **Integrador de Atalhos (Wayland)** | Rust (`ashpd::desktop::global_shortcuts` + `register_host_app`) | Registra identidade host (`org.freedesktop.host.portal.Registry`) com App ID oficial `io.github.marcospaulo12345.QuickWrite` (exige `.desktop` correspondente). Registra e escuta os 3 atalhos diretos configuráveis (e atalhos opcionais de modo clipboard para terminais) via `org.freedesktop.portal.GlobalShortcuts`, aguardando `Deactivated` antes da captura. **Não utiliza `tauri-plugin-global-shortcut`** no GNOME Wayland. |
| **Integrador de Entrada (Wayland)** | Rust (`ashpd::desktop::remote_desktop` + `reis`/`libei` sobre `tokio::io::unix::AsyncFd`) | Negocia sessão persistente (`PersistMode::ExplicitlyRevoked` + `restore_token`) para injetar `Ctrl+C`/`Ctrl+V` sem `sudo`. Usa loop próprio sobre `AsyncFd<ei::Context>` (evitando bug de lost-wakeup do `reis 0.6.1`), timestamps `CLOCK_MONOTONIC`, e task em background que responde `Ping`, mantém `latest_serial` sincronizado com `ei_keyboard.modifiers` e aguarda `depressed_mods == 0`. *(AT-SPI2 descartado na Fase 1; Plano B `ydotool` não necessário.)* |
| **Gerenciador de Clipboard** | Rust (`ashpd::desktop::clipboard` — `org.freedesktop.portal.Clipboard`) | Acoplado à sessão `RemoteDesktop` (**zero roubo de foco** no GNOME Mutter, substituindo `wl-clipboard` no fluxo principal). Detecta seleção vazia via ausência de `SelectionOwnerChanged`, lê seleção via `SelectionRead`, escreve resultado via `SetSelection`/`SelectionWrite`, confirma leitura pelo app alvo via `SelectionTransfer` antes de restaurar o clipboard anterior, e lê do próprio buffer em RAM quando `session_is_owner == true`. |
| **Pré/Pós-processador de Texto** | Rust puro (sem `regex`, testável isoladamente) | Aplica limite máximo de caracteres Unicode, extrai blocos `` ```...``` ``/`~~~...~~~` e URLs para placeholders livres de colisão (`[[QW_BLOCK_N]]`, `[[QW_URL_N]]`), mantém `` `inline code` `` visível para o modelo e valida sua preservação byte a byte pós-resposta, normaliza NBSP/NNBSP injetados pelo modelo, rejeita placeholders corrompidos e restaura conteúdo byte a byte. |
| **Camada de Provedores IA** | Rust (`reqwest` + `native-tls`, `serde_json`, `tokio-util`, trait `AiProvider`) | Abstrai provedores atrás de `AiProvider` + `run_transform_pipeline`. Na Fase 3 implementa **`OpenAiCompatProvider`** (`/chat/completions`, fail-fast 0 retries, `CancellationToken`, sem redirects HTTP, exige `privacy_acknowledged = true` + API key no Keyring + HTTPS externo), mantendo extensibilidade para motor local futuro. |
| **Notificações Interativas** | Rust (`notify-rust` / D-Bus `org.freedesktop.Notifications`) | Exibe avisos discretos (sem seleção, API não configurada, erro HTTP/rate-limit, timeout, fallback clipboard) e ação para restaurar o último texto original no clipboard. |
| **Configuração e Segredos** | `quickwrite-core` (`toml`, `serde`, `url`, `oo7`) | Lê/grava `~/.config/quickwrite/config.toml` de forma não destrutiva (sem segredos; valida HTTPS em externos e loopback em HTTP local). Salva API keys **exclusivamente no GNOME Keyring** via `oo7` (Rust puro, sem `libsecret-dev`) atrás de trait `SecretStore`; salva `restore_token` em `~/.local/state/quickwrite/restore_token` (`0600`). |
| **Tray e Instância Única** | `quickwrite-daemon` (`ksni` + Unix socket `$XDG_RUNTIME_DIR/quickwrite.sock`) | Ícone "Q" na barra superior via D-Bus StatusNotifierItem puro (zero GTK/WebKit) com status e menu (*Abrir Configurações*, *Sair*). Uma 2ª invocação de `quickwrite` sinaliza o daemon via socket `0600` para abrir Configurações e encerra imediatamente. |
| **UI de Configurações sob demanda** | `src-tauri/` (`quickwrite-settings`: Tauri 2 + `tauri-plugin-single-instance` + React/TypeScript) | Subprocesso lançado pelo daemon apenas ao abrir Configurações; ao fechar no `X`, o processo encerra totalmente devolvendo 100% da memória WebKitGTK/GPU ao sistema operacional. |
| **Logger Sanitizado** | `quickwrite-core` (`tracing` + `tracing-subscriber` + `tracing-appender`) | Rotação diária em `~/.local/state/quickwrite/logs/` retendo no máximo **5 arquivos**. Grava apenas metadados via struct tipada `AuditEvent` — proibido por sistema de tipos logar texto de entrada, saída da IA ou credenciais. |

---

## 3. Fluxos principais

### 3.1 Fluxo feliz (App GUI com texto selecionado)

```mermaid
sequenceDiagram
    participant U as Usuário (IDE/Browser/Chat)
    participant GS as Portal GlobalShortcuts
    participant QW as QuickWrite Core (Rust)
    participant RD as Portal RemoteDesktop + Clipboard
    participant AI as API OpenAI-compatible (HTTPS / Groq)

    U->>GS: Aciona atalho (ex.: Traduzir PT→EN)
    GS->>QW: Sinal Activated(translate_pt_en)
    QW->>QW: Verifica lock + privacy_acknowledged + API key no Keyring
    QW->>RD: Salva clipboard atual (texto) + captura seleção
    alt Nenhum texto selecionado
        QW->>U: Notificação discreta ("Nenhum texto selecionado")
    else Texto capturado (dentro do limite de chars)
        QW->>QW: Guarda original em RAM + Mascara blocos ``` e URLs
        QW->>U: Atualiza ícone tray ("Processando...")
        QW->>AI: POST /chat/completions (HTTPS, system prompt estrito + <text>...</text>)
        AI-->>QW: Texto transformado
        QW->>QW: Valida placeholders e `inline code` + restaura ``` e URLs byte a byte
        alt Foco preservado e app não é terminal
            QW->>RD: Escreve resultado no clipboard + injeta Ctrl+V
            QW->>RD: Aguarda SelectionTransfer + restaura clipboard anterior (texto)
        else Foco mudou ou colagem indisponível
            QW->>RD: Mantém resultado no clipboard
            QW->>U: Notificação ("Resultado pronto no clipboard — cole com Ctrl+V")
        end
        QW->>U: Restaura ícone tray (Pronto)
    end
```

### 3.2 Fluxo de bloqueio, erros e fail-fast na API

1. Antes de qualquer tráfego de rede, o `OpenAiCompatProvider` verifica `privacy_acknowledged == true`, política de URL (`https://` para hosts externos) e existência de `provider_api_key` no GNOME Keyring (`oo7`). Se algum pré-requisito faltar, aborta localmente sem enviar dados e avisa o usuário.
2. Em caso de erro HTTP (`401`/`403` autenticação, `404` modelo inválido, `429` rate limit com `Retry-After`, `5xx` servidor), falha de rede, timeout (`timeout_ms`), cancelamento (`CancellationToken`), resposta truncada (`finish_reason: "length"`), resposta vazia ou corrupção de placeholder/`` `inline code` ``:
   - Política **fail-fast (0 retries automáticos)**;
   - O texto original no aplicativo permanece **intacto**;
   - O erro é classificado em `ProviderError`/`PipelineError` sanitizado (sem corpo HTTP, texto do usuário ou credencial) e exibido em notificação acionável.

### 3.3 Fluxo seguro para Terminais (`ptyxis` / `gnome-terminal`)

- O QuickWrite **nunca** injeta `Ctrl+C` nem tenta substituir seleção colando em janelas de terminal (confirmado ao vivo na Fase 1: `Ctrl+C` envia `SIGINT` para o terminal/CLI e colar não substitui seleção).
- **Estratégia confirmada na Fase 1 ([D-012](DECISIONS.md)):** como AT-SPI2 não detecta janelas de Antigravity/`ptyxis` com `toolkit-accessibility = false`, o MVP v0.1 **não** depende de AT-SPI2 nem de extensão GNOME Shell. O uso seguro em Terminais (`claude`/`codex` CLI) usa **modo explícito de processamento do clipboard** (o usuário copia com `Ctrl+Shift+C`, aciona o comando/atalho explícito de clipboard, recebe o texto processado no clipboard + notificação e cola com `Ctrl+Shift+V`), preservando a regra de os 3 atalhos diretos nunca processarem o clipboard por acidente sem seleção.

---

## 4. Contratos internos essenciais

### 4.1 Trait `AiProvider`
```text
TransformRequest {
    operation: Operation (TranslatePtEn | FixPt | ImprovePrompt),
    masked_text: String,
    placeholder_prefix: String,
    timeout_ms: u64,
    cancel_token: CancellationToken,
}

TransformResponse {
    output_text: String,
    latency_ms: u64,
    provider_id: String,
    model_id: String,
}
```
- **Regra de validação de endpoint:** URLs com esquema `http://` são permitidas **somente** para `127.0.0.1`, `localhost` ou `[::1]`. Qualquer host externo exige `https://`. URLs com credenciais embutidas (`user:pass@host`) são sempre bloqueadas.

### 4.2 Estrutura de configuração (`~/.config/quickwrite/config.toml`)
- `shortcuts`: mapeamento de IDs das 3 operações (e modo clipboard explícito, se aplicável) e triggers preferenciais para o portal.
- `limits`: `max_chars` (padrão `8000`), `timeout_ms` (padrão `15000`), `clipboard_restore_delay_ms` (padrão `80`).
- `provider`: `kind` (`"openai_compat"`, extensível no futuro), `name` (`"Groq"`), `base_url` (`"https://api.groq.com/openai/v1"`), `model` (`"openai/gpt-oss-120b"`), `privacy_acknowledged` (`false` por padrão). *(Chave de API `provider_api_key` **não** fica neste arquivo — reside exclusivamente no GNOME Keyring via `oo7`.)*
- `behavior`: `restore_clipboard` (`true`), `autostart` (`false`).

---

## 5. Limites arquiteturais e gestão de memória

- **Isolamento de WebView por processo (validado na Fase 2):** no Linux/NVIDIA, abrir uma WebView WebKitGTK em processo único retém ~270 MB RSS mesmo após `window.destroy()` (contexto EGL + `WebKitNetworkProcess`). Separar o daemon residente `quickwrite` (Rust puro + `ksni`, **17,5–17,6 MB RSS**) do subprocesso `quickwrite-settings` (Tauri 2 + React/TS, que encerra ao fechar no `X`) garante devolução de **100%** dos ~490 MB de WebKitGTK/GPU ao fechar Configurações.
- **Zero dependências privilegiadas em runtime:** toda interação com o compositor ocorre via D-Bus do usuário (`xdg-desktop-portal`, `Notifications`, `Secret Service`).
- **Compatibilidade futura:** a separação em traits (`ShortcutBackend`, `InputBackend`, `ClipboardBackend`, `AiProvider`) permite adicionar outros compositores Wayland, X11 ou outros sistemas operacionais no futuro sem reescrever o núcleo nem a UI React/TS.

