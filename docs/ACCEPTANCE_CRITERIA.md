# Critérios de aceitação — QuickWrite MVP v0.1

**Status:** Aprovado na entrevista de descoberta (`/grill-me` em 2026-12-14) e atualizado em 2026-12-28 (Fase 3: pivot aprovado para modo API-only via provedor OpenAI-compatible/Groq).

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
- [ ] **AC-07 (Original intacto em falha):** em erro de rede, chave ausente/inválida (`401`/`403`), rate limit (`429`), erro `5xx`, timeout (padrão 15 s), cancelamento ou resposta vazia/truncada/corrompida, o texto selecionado no aplicativo permanece intacto (política fail-fast, 0 retries).
- [ ] **AC-08 (Recuperação em RAM):** após substituição bem-sucedida, o último texto original fica disponível em memória (ex.: via menu tray / notificação) para restauração caso `Ctrl+Z` falhe no aplicativo alvo, e desaparece ao encerrar o app.
- [ ] **AC-09 (Concorrência):** acionar um segundo atalho enquanto uma operação está em andamento não dispara execução paralela conflitante.
- [ ] **AC-10 (Limite de tamanho):** seleções acima do teto configurável (padrão 8.000 caracteres) são rejeitadas antes da inferência com notificação clara, preservando o texto original.

---

## 2. Preservação de código, identificadores e formatação

- [x] **AC-11 (Bateria de benchmark ≥ 15 casos):** suíte fixa com **18 textos reais** (6 por operação em `crates/quickwrite-core/benchmarks/cases.json`) contendo blocos `` ```...``` ``, `` `inline code` ``, URLs, caminhos de arquivo, flags CLI (`--dry-run`) e identificadores (`camelCase`, `snake_case`, `PascalCase`). *(Verificado na Fase 3.)*
- [x] **AC-12 (Blocos de código, URLs e `` `inline code` `` — 100%):** **100%** dos blocos `` ```...``` ``, URLs mascarados e spans `` `inline code` `` são preservados **byte a byte** na saída final (18/18 em `openai/gpt-oss-120b` e `qwen/qwen3.8-27b`; [PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)).
- [x] **AC-13 (Proteção contra corrupção de placeholder / `` `inline code` ``):** testes automatizados comprovam que, se o modelo omitir, duplicar ou alterar qualquer placeholder ou trecho `` `inline code` ``, o QuickWrite aborta a operação com erro tipado seguro sem devolver texto corrompido.
- [x] **AC-14 (Zero preâmbulos — 0%):** **0%** das saídas na bateria de benchmark contêm prefixos/sufixos conversacionais (*"Here is..."*, *"Claro, segue..."*, etc.). *(18/18 sem preâmbulos na Fase 3.)*
- [x] **AC-15 (Formatação texto/Markdown):** quebras de linha, parágrafos e listas em texto puro/Markdown são preservados; revisão manual do usuário aprova fidelidade e ausência de requisitos inventados nos 18 casos ([PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)). *(Aprovado na Fase 3.)*

---

## 3. Matriz de compatibilidade real (Ubuntu 26.04 / GNOME 50 Wayland)

- [ ] **AC-16 (IDE/Editor):** substituição direta verificada em pelo menos 1 IDE instalada (`antigravity`, `zed` ou `code`).
- [ ] **AC-17 (Navegador):** substituição direta verificada no `firefox` (ex.: campo de texto no GitHub ou chat web).
- [ ] **AC-18 (Chat):** substituição direta verificada em pelo menos 1 app de chat (desktop ou web).
- [ ] **AC-19 (Terminal seguro):** validado em `ptyxis` ou `gnome-terminal` com CLI interativa em execução (ex.: `claude`/`codex`), comprovando que o QuickWrite **nunca** envia `Ctrl+C` (`SIGINT`) nem sobrescreve/duplica texto cegamente, entregando o resultado com segurança no clipboard.
- [ ] **AC-20 (Troca de foco / fallback):** se a colagem automática não for segura ou o foco mudar durante o processamento, o resultado fica no clipboard e o usuário é avisado por notificação.

---

## 4. Desempenho e recursos (no hardware de referência)

- [x] **AC-21 (Latência API externa HTTPS):** para textos curtos (~50–300 palavras) no modelo padrão via API OpenAI-compatible (Groq): **mediana ≤ 3,0 s** e **p95 ≤ 5,0 s**. *(Medido na Fase 3: `openai/gpt-oss-120b` obteve mediana **649 ms** e p95 **880 ms**; reconfirmar ponta a ponta com captura/colagem na Fase 6.)*
- [x] **AC-22 (Carga a frio / VRAM local):** **N/A no MVP v0.1** enquanto execução local (Ollama) estiver adiada ([D-006](DECISIONS.md)).
- [x] **AC-23 (Consumo de RAM em idle):** com a janela de Configurações fechada, o processo QuickWrite em background consome **≤ 50 MB RSS**. *(Validado na Fase 2: 17,5–17,6 MB RSS; reconfirmar na Fase 6 após integração final.)*
- [x] **AC-24 (WebView sob demanda):** abrir e fechar a janela de Configurações libera o processo/memória da WebView, retornando ao patamar idle (≤ 50 MB RSS). *(Validado na Fase 2: 17,6 MB RSS pós-fechamento.)*

---

## 5. Privacidade, segurança e consentimento

- [ ] **AC-25 (Consentimento explícito obrigatório):** antes de `privacy_acknowledged = true` e chave cadastrada no GNOME Keyring, nenhum pacote é enviado à internet e qualquer tentativa falha localmente sem alterar o texto original. *(Validado em teste automatizado na Fase 3; revalidar ponta a ponta na Fase 6.)*
- [ ] **AC-26 (Fail-fast e zero vazamento de credenciais/payload em erros):** em erros HTTP (`401`/`429`/`5xx`), timeout ou cancelamento, nenhuma requisição é reenviada automaticamente e nem a chave de API nem o texto do usuário aparecem em mensagens de erro ou logs. *(Validado em teste automatizado na Fase 3; reauditar na Fase 6.)*
- [ ] **AC-27 (HTTPS obrigatório):** tentativa de configurar URL `http://` para provedor externo (não-loopback) ou URL com credenciais embutidas é bloqueada com erro de validação. *(Validado em teste automatizado na Fase 3; revalidar na UI na Fase 5/6.)*
- [ ] **AC-28 (Segredos protegidos):** API key é gravada exclusivamente no GNOME Keyring; inspeção de `~/.config/quickwrite/config.toml` comprova ausência de credenciais.
- [ ] **AC-29 (Logs sanitizados e zero histórico):** após executar as 3 operações (incluindo um erro forçado), inspeção de `~/.local/state/quickwrite/` e `~/.config/quickwrite/` comprova **zero** ocorrência de texto digitado pelo usuário, saída da IA ou chave de API.

---

## 6. Empacotamento, testes e Definição de Pronto (DoD)

- [ ] **AC-30 (Testes automatizados):** testes unitários e de integração (mascaramento, validação de placeholders, roteador de provedores, validação HTTPS, config/sanitização de logs) passam 100% (`cargo test` + checks frontend).
- [ ] **AC-31 (Instalação limpa `.deb`):** pacote `.deb` instala sem erros no Ubuntu 26.04, registra `.desktop` com App ID reverse-DNS reconhecido pelo `GlobalShortcuts` portal, funciona sem `sudo` e respeita a opção de autostart.
- [ ] **AC-32 (Aprovação final):** todos os critérios acima verificados com resultados reais (sem afirmações não testadas) e aprovados explicitamente pelo usuário após revisão de diff e uso real.

