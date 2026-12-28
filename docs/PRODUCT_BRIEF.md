# QuickWrite — Product Brief (MVP v0.1)

**Status:** Especificação consolidada após entrevista de descoberta (`/grill-me` em 2026-12-14) e atualizada na Fase 3 (2026-12-28: modo API-only no MVP v0.1).

---

## 1. Problema e objetivo

O usuário digita rapidamente e comete erros de português no dia a dia. Também precisa escrever prompts técnicos em inglês para ferramentas de IA, mas está aprendendo inglês — redigir diretamente em inglês desacelera o trabalho e quebra o foco.

O **QuickWrite** é um utilitário desktop pessoal para Ubuntu Linux, operado prioritariamente por teclado, que permite selecionar um texto em qualquer aplicativo suportado, acionar um atalho global e receber o texto processado diretamente no lugar da seleção (ou com fallback seguro no clipboard), com o mínimo de passos e sem custos recorrentes.

---

## 2. Ambiente-alvo e perfil de hardware (verificados)

- **Sistema operacional:** Ubuntu 26.04.1 LTS (Resolute Raccoon)
- **Sessão gráfica:** Wayland puro (`GNOME Shell 50.1`, `xdg-desktop-portal` 1.21.1, `xdg-desktop-portal-gnome` 50.0, `wl-clipboard` 2.2.1). Sessão GNOME X11 foi removida no GNOME 50.
- **Hardware de referência:**
  - CPU: Intel Core i5-12450H (12 threads)
  - RAM: 14 GiB totais (ambiente típico de trabalho com ~11 GiB em uso, exigindo baixo consumo em idle)
  - GPU: NVIDIA GeForce RTX 3050 Laptop (4 GiB VRAM)

---

## 3. Operações do MVP e ordem de prioridade

As três operações são **estritamente separadas** para garantir previsibilidade e controle total sobre o que a IA faz com o texto:

| Prioridade | Operação | Comportamento esperado |
|---|---|---|
| **1ª** | **Traduzir PT → EN** | Traduzir português para inglês técnico natural e direto (adequado a prompts, PRs, issues e mensagens de dev), fiel ao significado, preservando termos técnicos consagrados. |
| **2ª** | **Corrigir português** | Correção cirúrgica de ortografia, acentuação, pontuação e concordância, preservando o significado e o tom natural/informal do usuário. |
| **3ª** | **Melhorar prompt** | Organizar e clarificar instruções **mantendo o idioma original** (PT permanece PT; EN permanece EN), de forma enxuta, sem inventar requisitos, sem criar personas artificiais e sem inflar com templates desnecessários. |

**Regras invariantes nas 3 operações:**
- A saída deve conter **somente o texto transformado** (zero preâmbulos conversacionais como *"Here is the translation:"* ou notas explicativas).
- Nunca inventar fatos, restrições ou requisitos que não estavam no texto original.

---

## 4. Fluxo de uso e experiência

- **Acionamento:** 3 atalhos globais diretos e configuráveis (um por operação, sem menu intermediário).
- **Com texto selecionado:**
  1. Usuário seleciona o texto e aciona o atalho da operação desejada.
  2. QuickWrite exibe indicador discreto de processamento (status no ícone da barra superior / notificação leve).
  3. O resultado substitui diretamente a seleção no aplicativo ativo (sem janela de confirmação/preview).
  4. O clipboard anterior (texto) é restaurado de forma conservadora após a colagem; o último texto original permanece apenas em RAM para eventual recuperação.
- **Sem texto selecionado:**
  - Não executa nenhuma transformação, **não** lê o clipboard automaticamente e **não** simula `Ctrl+A`.
  - Exibe notificação discreta: *"Nenhum texto selecionado"*.
- **Concorrência e falhas:**
  - Não dispara múltiplas operações simultâneas (acionamento concorrente é ignorado com aviso ou permite cancelamento da operação em andamento).
  - Em erro, timeout, cancelamento ou resposta inválida/vazia, o texto original no aplicativo permanece intacto.
  - Em mudança de foco durante o processamento, terminal ou falha de colagem automática, o resultado é entregue de forma segura no clipboard com notificação (sem colar cegamente).

---

## 5. Aplicativos-alvo do MVP

### Incluídos no MVP v0.1
- **Substituição direta (apps GUI):**
  - IDEs e editores de código (`antigravity`, `zed`, `code`);
  - Navegadores web (`firefox` e similares — GitHub, chats web, ferramentas de IA, Gmail);
  - Apps de chat/comunicação desktop (Slack, Discord, Teams, Telegram).
- **Fluxo seguro via clipboard (Terminais):**
  - Emuladores de terminal (`ptyxis`, `gnome-terminal`) usados com CLIs como `claude` e `codex`.
  - Restrição crítica: o QuickWrite **nunca** deve enviar `Ctrl+C` (que envia `SIGINT` e mata a CLI) nem colar cegamente esperando substituição de seleção em terminais. A detecção de janela via AT-SPI2 será validada na Fase 1; caso não seja confiável, o MVP fornecerá modo/atalho explícito de processamento via clipboard para terminais (sem extensão do GNOME Shell na v0.1).

### Explicitamente fora do MVP v0.1
- Editores ricos e preservação de HTML/RTF (Google Docs, Notion, LibreOffice, Obsidian);
- Suporte a X11, Windows e macOS;
- Janela de preview/diff antes de substituir ou janela de rascunho (*quick composer*) sem seleção;
- Perfis/tons customizáveis por operação ou editor de prompts na UI;
- Histórico persistente de textos em disco;
- Extensão dedicada do GNOME Shell (salvo aprovação explícita pós-Fase 1);
- Auto-updater em background, contas de usuário, sincronização, ditado por voz, mobile e SaaS.

---

## 6. Preservação de código, identificadores e formatação

- **Proteção híbrida determinística (Rust puro, sem `regex`):**
  - Mascaramento determinístico (pré/pós-processamento em código) de **blocos de código cercados (`` ```...``` `` / `~~~...~~~`)** e **URLs**, com prevenção de colisão de placeholders e restauração byte a byte na saída; se o modelo corromper, duplicar ou omitir qualquer placeholder, a substituição é abortada com aviso seguro sem tocar no texto original.
  - **`` `inline code` `` mantido visível ao modelo** (para melhor concordância gramatical e contexto) com **verificação determinística pós-resposta** exigindo preservação literal de todos os spans originais (aborto seguro se alterado ou omitido), além de preservação de caminhos de arquivo, flags de CLI e identificadores (`camelCase`, `snake_case`, `PascalCase`).
  - Preservação de estrutura de texto puro e Markdown (parágrafos, quebras de linha, listas).
- **Limite de tamanho:** teto configurável de caracteres Unicode (padrão: 8.000 caracteres) para proteger latência e cotas de API contra seleções acidentais de arquivos inteiros.

---

## 7. Processamento de IA, privacidade e segurança

- **Execução via API externa no MVP v0.1 (com abstração extensível para motor local futuro):**
  - Para poupar memória/VRAM do PC do usuário, o MVP v0.1 opera **somente via API externa** usando um adaptador genérico **OpenAI-compatible** (`/chat/completions`, preset padrão **Groq** em `https://api.groq.com/openai/v1`), mantendo a trait `AiProvider` desacoplada para adicionar motor local (ex.: Ollama/`llama-server`) no futuro sem reescrever o núcleo.
  - **Consentimento explícito único na configuração (`privacy_acknowledged = true`):** nenhuma requisição sai da máquina até que o usuário confirme o aviso de privacidade e cadastre sua chave de API no GNOME Keyring.
  - Aviso claro sobre políticas de privacidade/treino do provedor ao configurar (Groq não treina modelos com dados do plano gratuito).
  - **HTTPS obrigatório** para qualquer endpoint remoto (`http://` permitido somente em `localhost`/`127.0.0.1`/`[::1]`), bloqueio de credenciais embutidas na URL e política **fail-fast (0 retries automáticos)**.
- **Armazenamento, segredos e logs:**
  - Configurações em `~/.config/quickwrite/config.toml` (XDG), sem credenciais.
  - Chaves de API exclusivamente no **GNOME Keyring (Freedesktop Secret Service via `oo7`)** — nunca em texto plano.
  - Zero histórico de textos persistido em disco (último original mantido apenas em RAM e descartado ao encerrar).
  - Logs técnicos em `~/.local/state/quickwrite/logs/` com rotação diária (máx. 5 arquivos) contendo apenas metadados tipados (`AuditEvent`: timestamp, operação, provedor, latência, tamanho em chars, desfecho e classificação de erro) — **nunca** texto do usuário, saída da IA ou credenciais.

---

## 8. Interface, stack e distribuição aprovadas

- **Interface no MVP:** ícone discreto na barra superior (*tray*) indicando status + janela simples de Configurações criada **sob demanda** e destruída ao fechar (para manter RAM idle ≤ 50 MB).
- **Stack técnica aprovada:** **Tauri 2** (backend em **Rust** com `ashpd` para Portais XDG nativos do GNOME) + **React + TypeScript** para a janela de Configurações sob demanda.
- **Distribuição no Ubuntu:** pacote **`.deb`** nativo (instalando o arquivo `.desktop` com App ID reverse-DNS exigido pelo `GlobalShortcuts` portal), autostart opcional via `~/.config/autostart/`, atualização manual e execução sem `sudo`.
