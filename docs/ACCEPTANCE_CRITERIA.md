# Critérios de aceitação — QuickWrite MVP v0.1

**Status:** Aprovado na entrevista de descoberta (`/grill-me` em 2026-12-14).

Um requisito só é considerado concluído quando verificado com evidência real no ambiente-alvo (**Ubuntu 26.04.1 LTS / GNOME 50.1 Wayland / i5-12450H / 14 GiB RAM / RTX 3050 4 GiB VRAM**).

---

## 1. Critérios funcionais

### 1.1 Operações (em ordem de prioridade)
- [ ] **AC-01 (Traduzir PT→EN):** texto selecionado em português é traduzido para inglês técnico natural e direto, mantendo significado e termos técnicos consagrados, sem preâmbulos nem explicações.
- [ ] **AC-02 (Corrigir PT):** texto selecionado em português com erros de digitação, acentuação, pontuação ou concordância é corrigido de forma cirúrgica preservando o tom natural do usuário.
- [ ] **AC-03 (Melhorar prompt):** prompt selecionado é reorganizado e clarificado **mantendo o idioma original** (PT→PT ou EN→EN), de forma enxuta, sem inventar requisitos nem adicionar personas/templates artificiais.

### 1.2 Fluxo, atalhos e recuperação de falhas
- [ ] **AC-04 (Atalhos diretos):** os 3 atalhos globais configuráveis funcionam a partir de qualquer aplicativo sem abrir menu intermediário, registrados via `org.freedesktop.portal.GlobalShortcuts`.
- [ ] **AC-05 (Sem seleção):** acionar qualquer atalho sem texto selecionado não altera o aplicativo ativo, não lê nem processa o clipboard atual e exibe notificação discreta (*"Nenhum texto selecionado"*).
- [ ] **AC-06 (Substituição direta e clipboard):** em apps GUI suportados, o resultado substitui diretamente a seleção; após delay seguro, o clipboard anterior (texto) é restaurado sem provocar colagem do texto antigo.
- [ ] **AC-07 (Original intacto em falha):** em erro de rede, Ollama parado, timeout (padrão 15 s), cancelamento ou resposta vazia/corrompida, o texto selecionado no aplicativo permanece intacto.
- [ ] **AC-08 (Recuperação em RAM):** após substituição bem-sucedida, o último texto original fica disponível em memória (ex.: via menu tray / notificação) para restauração caso `Ctrl+Z` falhe no aplicativo alvo, e desaparece ao encerrar o app.
- [ ] **AC-09 (Concorrência):** acionar um segundo atalho enquanto uma operação está em andamento não dispara execução paralela conflitante.
- [ ] **AC-10 (Limite de tamanho):** seleções acima do teto configurável (padrão 8.000 caracteres) são rejeitadas antes da inferência com notificação clara, preservando o texto original.

---

## 2. Preservação de código, identificadores e formatação

- [ ] **AC-11 (Bateria de benchmark ≥ 15 casos):** suíte fixa com pelo menos 15 textos reais (5 por operação) contendo blocos `` ```...``` ``, `` `inline code` ``, URLs, caminhos de arquivo, flags CLI (`--dry-run`) e identificadores (`camelCase`, `snake_case`, `PascalCase`).
- [ ] **AC-12 (Blocos de código e URLs — 100%):** **100%** dos blocos `` ```...``` `` e URLs mascarados são preservados **byte a byte** na saída final.
- [ ] **AC-13 (Proteção contra corrupção de placeholder):** teste automatizado comprova que, se o modelo omitir ou alterar um placeholder, o QuickWrite aborta a substituição com aviso seguro em vez de colar texto corrompido.
- [ ] **AC-14 (Zero preâmbulos — 0%):** **0%** das saídas na bateria de benchmark contêm prefixos/sufixos conversacionais (*"Here is..."*, *"Claro, segue..."*, etc.).
- [ ] **AC-15 (Formatação texto/Markdown):** quebras de linha, parágrafos e listas em texto puro/Markdown são preservados; revisão manual do usuário aprova fidelidade e ausência de requisitos inventados nos ≥ 15 casos.

---

## 3. Matriz de compatibilidade real (Ubuntu 26.04 / GNOME 50 Wayland)

- [ ] **AC-16 (IDE/Editor):** substituição direta verificada em pelo menos 1 IDE instalada (`antigravity`, `zed` ou `code`).
- [ ] **AC-17 (Navegador):** substituição direta verificada no `firefox` (ex.: campo de texto no GitHub ou chat web).
- [ ] **AC-18 (Chat):** substituição direta verificada em pelo menos 1 app de chat (desktop ou web).
- [ ] **AC-19 (Terminal seguro):** validado em `ptyxis` ou `gnome-terminal` com CLI interativa em execução (ex.: `claude`/`codex`), comprovando que o QuickWrite **nunca** envia `Ctrl+C` (`SIGINT`) nem sobrescreve/duplica texto cegamente, entregando o resultado com segurança no clipboard.
- [ ] **AC-20 (Troca de foco / fallback):** se a colagem automática não for segura ou o foco mudar durante o processamento, o resultado fica no clipboard e o usuário é avisado por notificação.

---

## 4. Desempenho e recursos (no hardware de referência)

- [ ] **AC-21 (Latência local aquecida):** para textos curtos (~50–300 palavras) no modelo 3B–4B selecionado rodando na RTX 3050 (4 GiB VRAM): **mediana ≤ 3,0 s** e **p95 ≤ 5,0 s**.
- [ ] **AC-22 (Carga a frio):** primeira execução após modelo descarregado da VRAM completa em **≤ 10,0 s** (e libera VRAM automaticamente após o `keep_alive` configurado).
- [ ] **AC-23 (Consumo de RAM em idle):** com a janela de Configurações fechada, o processo QuickWrite em background consome **≤ 50 MB RSS**.
- [ ] **AC-24 (WebView sob demanda):** abrir e fechar a janela de Configurações libera o processo/memória da WebView, retornando ao patamar idle (≤ 50 MB RSS).

---

## 5. Privacidade, segurança e modo offline

- [ ] **AC-25 (100% offline por padrão):** com a interface de rede desconectada, as 3 operações locais funcionam integralmente via Ollama em `127.0.0.1`.
- [ ] **AC-26 (Zero fallback silencioso):** com Ollama parado e API externa cadastrada, nenhum pacote é enviado à internet automaticamente; o envio só ocorre após clique explícito do usuário na notificação de consentimento.
- [ ] **AC-27 (HTTPS obrigatório):** tentativa de configurar URL `http://` para provedor externo (não-loopback) é bloqueada com erro de validação.
- [ ] **AC-28 (Segredos protegidos):** API key é gravada exclusivamente no GNOME Keyring; inspeção de `~/.config/quickwrite/config.toml` comprova ausência de credenciais.
- [ ] **AC-29 (Logs sanitizados e zero histórico):** após executar as 3 operações (incluindo um erro forçado), inspeção de `~/.local/state/quickwrite/` e `~/.config/quickwrite/` comprova **zero** ocorrência de texto digitado pelo usuário, saída da IA ou chave de API.

---

## 6. Empacotamento, testes e Definição de Pronto (DoD)

- [ ] **AC-30 (Testes automatizados):** testes unitários e de integração (mascaramento, validação de placeholders, roteador de provedores, validação HTTPS, config/sanitização de logs) passam 100% (`cargo test` + checks frontend).
- [ ] **AC-31 (Instalação limpa `.deb`):** pacote `.deb` instala sem erros no Ubuntu 26.04, registra `.desktop` com App ID reverse-DNS reconhecido pelo `GlobalShortcuts` portal, funciona sem `sudo` e respeita a opção de autostart.
- [ ] **AC-32 (Aprovação final):** todos os critérios acima verificados com resultados reais (sem afirmações não testadas) e aprovados explicitamente pelo usuário após revisão de diff e uso real.

