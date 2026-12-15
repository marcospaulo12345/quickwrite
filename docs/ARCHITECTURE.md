# QuickWrite — Arquitetura (MVP v0.1)

**Status:** Arquitetura consolidada após descoberta (`/grill-me` em 2026-12-14) e **validada na Fase 1** (prova técnica no Ubuntu 26.04 / GNOME 50 Wayland em 2026-12-15; detalhes em [PHASE1_REPORT.md](PHASE1_REPORT.md)).

---

## 1. Visão geral

O QuickWrite é estruturado como um **aplicativo desktop Tauri 2 centrado no backend Rust**, projetado para operar em segundo plano com baixo consumo de RAM (≤ 50 MB RSS em idle). A interface web (React + TypeScript em WebKitGTK) **não permanece aberta em memória**: a janela de Configurações é instanciada sob demanda a partir do ícone da barra superior e destruída ao fechar.

```mermaid
flowchart TB
    User["Usuário (Teclado)"] -->|Atalho global| PortalGS["GNOME 50 / xdg-desktop-portal\n(GlobalShortcuts)"]
    PortalGS -->|Sinal Activated via D-Bus| Core["Orquestrador (Rust)"]

    subgraph App["QuickWrite (Tauri 2 — Processo Rust em background)"]
        Tray["Tray / AppIndicator\n(Status + Menu)"]
        Core
        Mask["Pré/Pós-processador\n(Máscara ``` e URLs + Validação)"]
        Router["Roteador de Provedores IA\n(Trait AIProvider)"]
        Cfg["Config Store (TOML XDG)\n+ Secret Store (GNOME Keyring)"]
        Log["Logger Sanitizado\n(Apenas Metadados)"]
        Win["Janela Configurações (React/TS)\n(Criada sob demanda / destruída ao fechar)"]
    end

    Tray -->|Abrir Config| Win
    Win -->|Comandos Tauri IPC| Cfg
    Core --> Mask
    Core --> Router
    Core --> Log

    Core -->|Injeção Ctrl+C / Ctrl+V| PortalRD["xdg-desktop-portal\n(RemoteDesktop + libei / restore_token)"]
    Core -->|Leitura/Escrita Zero-Focus-Steal| Clip["xdg-desktop-portal\n(org.freedesktop.portal.Clipboard)"]
    Core -->|Notificações + Ação Consentimento| Notif["org.freedesktop.Notifications"]

    Router -->|Padrão Offline (127.0.0.1)| Ollama["Ollama (/api/chat + keep_alive)\nou llama-server local"]
    Router -->|Opt-in explícito (HTTPS)| Cloud["API Externa OpenAI-compatible\n(ex.: Groq / OpenRouter)"]
```

---

## 2. Componentes e responsabilidades

| Componente | Tecnologia / Crates previstas | Responsabilidade |
|---|---|---|
| **Orquestrador de Fluxo** | Rust (`tokio`) | Máquina de estados de uma operação (`Idle → Capturing → Masking → Inferring → Applying → Restoring`), controle de concorrência (lock de execução única), timeout, cancelamento e armazenamento temporário do último texto original em RAM. |
| **Integrador de Atalhos (Wayland)** | Rust (`ashpd::desktop::global_shortcuts` + `register_host_app`) | Registra identidade host (`org.freedesktop.host.portal.Registry`) com App ID oficial `io.github.marcospaulo12345.QuickWrite` (exige `.desktop` correspondente). Registra e escuta os 3 atalhos diretos configuráveis (e atalhos opcionais de modo clipboard para terminais) via `org.freedesktop.portal.GlobalShortcuts`, aguardando `Deactivated` antes da captura. **Não utiliza `tauri-plugin-global-shortcut`** no GNOME Wayland. |
| **Integrador de Entrada (Wayland)** | Rust (`ashpd::desktop::remote_desktop` + `reis`/`libei` sobre `tokio::io::unix::AsyncFd`) | Negocia sessão persistente (`PersistMode::ExplicitlyRevoked` + `restore_token`) para injetar `Ctrl+C`/`Ctrl+V` sem `sudo`. Usa loop próprio sobre `AsyncFd<ei::Context>` (evitando bug de lost-wakeup do `reis 0.6.1`), timestamps `CLOCK_MONOTONIC`, e task em background que responde `Ping`, mantém `latest_serial` sincronizado com `ei_keyboard.modifiers` e aguarda `depressed_mods == 0`. *(AT-SPI2 descartado na Fase 1; Plano B `ydotool` não necessário.)* |
| **Gerenciador de Clipboard** | Rust (`ashpd::desktop::clipboard` — `org.freedesktop.portal.Clipboard`) | Acoplado à sessão `RemoteDesktop` (**zero roubo de foco** no GNOME Mutter, substituindo `wl-clipboard` no fluxo principal). Detecta seleção vazia via ausência de `SelectionOwnerChanged`, lê seleção via `SelectionRead`, escreve resultado via `SetSelection`/`SelectionWrite`, confirma leitura pelo app alvo via `SelectionTransfer` antes de restaurar o clipboard anterior, e lê do próprio buffer em RAM quando `session_is_owner == true`. |
| **Pré/Pós-processador de Texto** | Rust puro (testável isoladamente) | Aplica limite máximo de caracteres, extrai blocos `` ```...``` `` e URLs para placeholders imutáveis (`[[QW_BLOCK_N]]`, `[[QW_URL_N]]`), valida integridade dos placeholders e de `` `inline code` `` na resposta, remove ruído de borda se aplicável e restaura conteúdo byte a byte. |
| **Camada de Provedores IA** | Rust (`reqwest`, trait `AiProvider`) | Abstrai provedores atrás de um contrato único: (1) **OllamaProvider** (API nativa `/api/chat` com `keep_alive` e timeout); (2) **OpenAiCompatProvider** (cobre `llama-server` local em HTTP loopback e APIs externas gratuitas exigindo HTTPS). |
| **Notificações Interativas** | Rust (`notify-rust` / D-Bus `org.freedesktop.Notifications`) | Exibe avisos discretos (sem seleção, erro, timeout, fallback clipboard) e notificações com **botão de ação explícita** (ex.: *"Ollama indisponível. Enviar para [Provedor]?"* com ações *Enviar* / *Cancelar*, e ação para restaurar original no clipboard). |
| **Configuração e Segredos** | Rust (`toml`, `serde`, `oo7` ou `keyring`) | Lê/grava `~/.config/quickwrite/config.toml` (sem segredos) e salva/recupera API keys e `restore_token` no GNOME Keyring (Secret Service) / armazenamento local protegido. |
| **Tray e UI sob demanda** | Tauri 2 Tray + React + TypeScript | Ícone na barra superior com estado (`Local`, `Processando`, `Nuvem ativa`, `Erro`) e menu rápido (`Configurações`, `Restaurar último original`, `Sair`). Janela React/TS de Configurações instanciada apenas quando solicitada e destruída no evento de fechamento. |
| **Logger Sanitizado** | Rust (`tracing` + `tracing-subscriber` com rotação) | Grava apenas metadados em `~/.local/state/quickwrite/` (timestamp, operação, provedor, latência ms, contagem de chars, status/tipo de erro). Proibido por contrato logar texto de entrada, saída da IA ou headers/chaves. |

---

## 3. Fluxos principais

### 3.1 Fluxo feliz (App GUI com texto selecionado)

```mermaid
sequenceDiagram
    participant U as Usuário (IDE/Browser/Chat)
    participant GS as Portal GlobalShortcuts
    participant QW as QuickWrite Core (Rust)
    participant RD as Portal RemoteDesktop + Clipboard
    participant AI as Ollama Local (127.0.0.1)

    U->>GS: Aciona atalho (ex.: Traduzir PT→EN)
    GS->>QW: Sinal Activated(translate_pt_en)
    QW->>QW: Verifica lock (sem operação em andamento)
    QW->>RD: Salva clipboard atual (texto) + captura seleção
    alt Nenhum texto selecionado
        QW->>U: Notificação discreta ("Nenhum texto selecionado")
    else Texto capturado (dentro do limite de chars)
        QW->>QW: Guarda original em RAM + Mascara blocos ``` e URLs
        QW->>U: Atualiza ícone tray ("Processando...")
        QW->>AI: POST /api/chat (system prompt estrito + texto mascarado + keep_alive)
        AI-->>QW: Texto transformado
        QW->>QW: Valida placeholders + restaura ``` e URLs byte a byte
        alt Foco preservado e app não é terminal
            QW->>RD: Escreve resultado no clipboard + injeta Ctrl+V
            QW->>RD: Aguarda delay seguro + restaura clipboard anterior (texto)
        else Foco mudou ou colagem indisponível
            QW->>RD: Mantém resultado no clipboard
            QW->>U: Notificação ("Resultado pronto no clipboard — cole com Ctrl+V")
        end
        QW->>U: Restaura ícone tray (Idle)
    end
```

### 3.2 Fluxo de falha do motor local com consentimento explícito para API externa

1. Orquestrador tenta chamar o provedor local configurado (`Ollama` em `127.0.0.1`).
2. Ocorre falha de conexão (Ollama parado), erro de inferência ou timeout.
3. O texto original no aplicativo permanece **intacto**.
4. Se **não** houver API externa cadastrada: exibe notificação de erro informando o motivo (ex.: *"Ollama não está em execução"*).
5. Se **houver** API externa cadastrada: exibe notificação interativa perguntando explicitamente: *"Motor local indisponível. Enviar texto para `<nome_provedor>` (nuvem)?"* com botões **[Enviar via nuvem]** e **[Cancelar]**.
6. Se o usuário cancelar ou ignorar (expiração): nada sai da máquina.
7. Se o usuário clicar em **[Enviar via nuvem]**:
   - Envia o texto já mascarado via **HTTPS** para o provedor cadastrado;
   - Ao receber a resposta, valida e restaura placeholders;
   - Como o clique na notificação pode ter alterado o foco/seleção da janela original, entrega o resultado de forma segura no **clipboard** + notificação de conclusão (ou substitui apenas se foco/seleção continuarem comprovadamente íntegros).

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
    timeout_ms: u64,
}

TransformResponse {
    output_text: String,
    latency_ms: u64,
    provider_id: String,
    model_id: String,
}
```
- **Regra de validação de endpoint:** URLs com esquema `http://` são permitidas **somente** para `127.0.0.1`, `localhost` ou `::1`. Qualquer host externo exige `https://`.

### 4.2 Estrutura de configuração (`~/.config/quickwrite/config.toml`)
- `shortcuts`: mapeamento de IDs das 3 operações (e modo clipboard explícito, se aplicável) e triggers preferenciais para o portal.
- `limits`: `max_chars` (padrão `8000`), `timeout_ms` (padrão `15000`), `clipboard_restore_delay_ms`.
- `local_provider`: `kind` (`ollama` | `openai_compat`), `base_url` (`http://127.0.0.1:11434`), `model`, `keep_alive` (`"5m"`).
- `external_provider`: `enabled` (`false` por padrão), `name`, `base_url` (HTTPS obrigatório), `model`, `privacy_acknowledged` (`bool`). *(Chave de API **não** fica neste arquivo — reside no GNOME Keyring.)*
- `behavior`: `restore_clipboard` (`true`), `autostart` (`false`).

---

## 5. Limites arquiteturais e gestão de memória

- **Janela WebView sob demanda:** a janela Tauri de Configurações inicia **não criada** (`visible: false` / criação dinâmica via `WebviewWindowBuilder` ao clicar em *Configurações* no tray) e é **destruída** no fechamento, mantendo apenas o runtime Rust + tray em memória (meta ≤ 50 MB RSS em idle).
- **Zero dependências privilegiadas em runtime:** toda interação com o compositor ocorre via D-Bus do usuário (`xdg-desktop-portal`, `Notifications`, `Secret Service`).
- **Compatibilidade futura:** a separação em traits (`ShortcutBackend`, `InputBackend`, `ClipboardBackend`, `AiProvider`) permite adicionar outros compositores Wayland, X11 ou outros sistemas operacionais no futuro sem reescrever o núcleo nem a UI React/TS.

