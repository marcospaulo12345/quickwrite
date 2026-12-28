# Critérios de aceitação — QuickWrite MVP v0.1

**Status:** Aprovado na entrevista de descoberta (`/grill-me` em 2026-12-14) e atualizado em 2026-12-28 (Fase 3: pivot aprovado para modo API-only via provedor OpenAI-compatible/Groq).

Um requisito só é considerado concluído quando verificado com evidência real no ambiente-alvo (**Ubuntu 26.04.1 LTS / GNOME 50.1 Wayland / i5-12450H / 14 GiB RAM / RTX 3050 4 GiB VRAM**).

---

## 1. Critérios funcionais

### 1.1 Operações (em ordem de prioridade)
- [x] **AC-01 (Traduzir PT→EN):** texto selecionado em português é traduzido para inglês técnico natural e direto, mantendo significado e termos técnicos consagrados, sem preâmbulos nem explicações. *(Validado ao vivo na Fase 4: 353–606 ms.)*
- [x] **AC-02 (Corrigir PT):** texto selecionado em português com erros de digitação, acentuação, pontuação ou concordância é corrigido de forma cirúrgica preservando o tom natural do usuário. *(Validado ao vivo na Fase 4: 465 ms.)*
- [x] **AC-03 (Melhorar prompt):** prompt selecionado é reorganizado e clarificado **mantendo o idioma original** (PT→PT ou EN→EN), de forma enxuta, sem inventar requisitos nem adicionar personas/templates artificiais. *(Validado ao vivo na Fase 4: 604 ms.)*

### 1.2 Fluxo, atalhos e recuperação de falhas
- [x] **AC-04 (Atalhos diretos):** os 3 atalhos globais configuráveis (e os 3 atalhos dedicados de modo clipboard) funcionam a partir de qualquer aplicativo sem abrir menu intermediário, registrados via `org.freedesktop.portal.GlobalShortcuts`. *(Validado ao vivo na Fase 4: 6/6 vinculados.)*
- [x] **AC-05 (Sem seleção):** acionar qualquer atalho sem texto selecionado não altera o aplicativo ativo, não lê nem processa o clipboard atual e exibe notificação discreta (*"Nenhum texto selecionado"*). *(Validado ao vivo e em teste unitário na Fase 4.)*
- [x] **AC-06 (Substituição direta e clipboard):** em apps GUI suportados, o resultado substitui diretamente a seleção; após delay seguro, o clipboard anterior (texto) é restaurado sem provocar colagem do texto antigo. *(Validado ao vivo na Fase 4.)*
- [x] **AC-07 (Original intacto em falha):** em erro de rede, chave ausente/inválida (`401`/`403`), rate limit (`429`), erro `5xx`, timeout (padrão 15 s), cancelamento ou resposta vazia/truncada/corrompida, o texto selecionado no aplicativo permanece intacto (política fail-fast, 0 retries). *(Validado em testes automatizados das Fases 3 e 4.)*
- [x] **AC-08 (Recuperação em RAM):** após substituição bem-sucedida, o último texto original fica disponível em memória (via menu tray e botão `[Restaurar original]` nas notificações de modo clipboard/fallback) para restauração caso `Ctrl+Z` falhe no aplicativo alvo, e desaparece ao encerrar o app. *(Validado ao vivo e em teste unitário na Fase 4.)*
- [x] **AC-09 (Concorrência):** acionar um segundo atalho enquanto uma operação está em andamento não dispara execução paralela conflitante (exibe aviso discreto e oferece cancelamento via tray). *(Validado em teste automatizado na Fase 4.)*
- [x] **AC-10 (Limite de tamanho):** seleções acima do teto configurável (padrão 8.000 caracteres Unicode) são rejeitadas antes da inferência com notificação clara, preservando o texto original. *(Validado em testes automatizados das Fases 3 e 4.)*

---

## 2. Preservação de código, identificadores e formatação

- [x] **AC-11 (Bateria de benchmark ≥ 15 casos):** suíte fixa com **18 textos reais** (6 por operação em `crates/quickwrite-core/benchmarks/cases.json`) contendo blocos `` ```...``` ``, `` `inline code` ``, URLs, caminhos de arquivo, flags CLI (`--dry-run`) e identificadores (`camelCase`, `snake_case`, `PascalCase`). *(Verificado na Fase 3.)*
- [x] **AC-12 (Blocos de código, URLs e `` `inline code` `` — 100%):** **100%** dos blocos `` ```...``` ``, URLs mascarados e spans `` `inline code` `` são preservados **byte a byte** na saída final (18/18 em `openai/gpt-oss-120b` e `qwen/qwen3.8-27b`; [PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)).
- [x] **AC-13 (Proteção contra corrupção de placeholder / `` `inline code` ``):** testes automatizados comprovam que, se o modelo omitir, duplicar ou alterar qualquer placeholder ou trecho `` `inline code` ``, o QuickWrite aborta a operação com erro tipado seguro sem devolver texto corrompido.
- [x] **AC-14 (Zero preâmbulos — 0%):** **0%** das saídas na bateria de benchmark contêm prefixos/sufixos conversacionais (*"Here is..."*, *"Claro, segue..."*, etc.). *(18/18 sem preâmbulos na Fase 3.)*
- [x] **AC-15 (Formatação texto/Markdown):** quebras de linha, parágrafos e listas em texto puro/Markdown são preservados; revisão manual do usuário aprova fidelidade e ausência de requisitos inventados nos 18 casos ([PHASE3_BENCHMARK.md](PHASE3_BENCHMARK.md)). *(Aprovado na Fase 3.)*

---

## 3. Matriz de compatibilidade real (Ubuntu 26.04 / GNOME 50 Wayland)

- [x] **AC-16 (IDE/Editor):** substituição direta verificada em pelo menos 1 IDE instalada (`antigravity`, `zed` ou `code`). *(Validado ao vivo na Fase 4.)*
- [x] **AC-17 (Navegador):** substituição direta verificada no `firefox` (ex.: campo de texto no GitHub ou chat web). *(Validado ao vivo na Fase 4.)*
- [x] **AC-18 (Chat):** substituição direta verificada em pelo menos 1 app de chat (desktop ou web). *(Validado ao vivo na Fase 4.)*
- [x] **AC-19 (Terminal seguro):** validado em `ptyxis` / `gnome-terminal`, comprovando que o modo explícito de clipboard (`<Super><Alt><Shift>t/c/p` e tray) **nunca** envia `Ctrl+C` (`SIGINT`) nem sobrescreve/duplica texto cegamente, entregando o resultado com segurança no clipboard + notificação com `[Restaurar original]`. *(Validado ao vivo na Fase 4: 354 ms.)*
- [x] **AC-20 (Troca de foco / fallback):** se a colagem automática não for confirmada via `SelectionTransfer`, o resultado permanece no clipboard (sem restaurar o antigo por cima) e o usuário é avisado por notificação com `[Restaurar original]`. *(Validado em teste automatizado na Fase 4.)*

---

## 4. Desempenho e recursos (no hardware de referência)

- [x] **AC-21 (Latência API externa HTTPS):** para textos curtos (~50–300 palavras) no modelo padrão via API OpenAI-compatible (Groq): **mediana ≤ 3,0 s** e **p95 ≤ 5,0 s**. *(Medido na Fase 3: `openai/gpt-oss-120b` obteve 649 ms p50 / 880 ms p95; validado ponta a ponta na Fase 4 em 353–606 ms.)*
- [x] **AC-22 (Carga a frio / VRAM local):** **N/A no MVP v0.1** enquanto execução local (Ollama) estiver adiada ([D-006](DECISIONS.md)).
- [x] **AC-23 (Consumo de RAM em idle):** com a janela de Configurações fechada, o processo QuickWrite em background consome **≤ 50 MB RSS**. *(Reconfirmado na Fase 6 no `.deb` instalado `/usr/bin/quickwrite`: **19,0 MB RSS idle** e **26,7–27,5 MB pós-uso real**; [PHASE6_AUDIT.md](PHASE6_AUDIT.md).)*
- [x] **AC-24 (WebView sob demanda):** abrir e fechar a janela de Configurações libera o processo/memória da WebView, retornando ao patamar idle (≤ 50 MB RSS). *(Validado na Fase 2 e revalidado na Fase 5 com a UI completa de 4 abas: `quickwrite-settings` encerra com status 0, **0 processos WebKitGTK vivos**, daemon em **27,5 MB RSS**.)*

---

## 5. Privacidade, segurança e consentimento

- [x] **AC-25 (Consentimento explícito obrigatório):** antes de `privacy_acknowledged = true` e chave cadastrada no GNOME Keyring, nenhum pacote é enviado à internet e qualquer tentativa falha localmente sem alterar o texto original. *(Validado em testes automatizados das Fases 3 e 4; revalidar na UI na Fase 5/6.)*
- [x] **AC-26 (Fail-fast e zero vazamento de credenciais/payload em erros):** em erros HTTP (`401`/`429`/`5xx`), timeout ou cancelamento, nenhuma requisição é reenviada automaticamente e nem a chave de API nem o texto do usuário aparecem em mensagens de erro ou logs. *(Validado em testes automatizados das Fases 3 e 4.)*
- [x] **AC-27 (HTTPS obrigatório):** tentativa de configurar URL `http://` para provedor externo (não-loopback) ou URL com credenciais embutidas é bloqueada com erro de validação. *(Validado em testes automatizados; revalidar na UI na Fase 5/6.)*
- [x] **AC-28 (Segredos protegidos):** API key é gravada exclusivamente no GNOME Keyring (`oo7`); inspeção de `~/.config/quickwrite/config.toml` na Fase 4 comprovou `ZERO_SECRETS_FOUND`.
- [x] **AC-29 (Logs sanitizados e zero histórico):** após executar todas as 3 operações ao vivo na Fase 4, inspeção de `~/.local/state/quickwrite/logs/` e `~/.config/quickwrite/config.toml` comprovou **zero** ocorrência de texto digitado pelo usuário, saída da IA ou chave de API.

---

## 6. Empacotamento, testes e Definição de Pronto (DoD)

- [x] **AC-30 (Testes automatizados):** testes unitários e de integração (mascaramento, validação de placeholders/inline code, provedor OpenAI-compat, `GET /models` e teste de conexão, validação HTTPS, autostart XDG, IPC Unix socket, config/sanitização de logs, orquestrador/concorrência/fallback/modo terminal) passam 100% (**46/46** `cargo test --workspace` + `clippy` + `tsc` + `eslint` + `vite build`).
- [x] **AC-31 (Instalação limpa `.deb`):** pacote `.deb` (`target/debian/quickwrite_0.1.0_amd64.deb`, 8,0 MB, gerado via `scripts/build-deb.sh`) instala sem erros no Ubuntu 26.04 (`sudo apt install`), registra `/usr/share/applications/io.github.marcospaulo12345.QuickWrite.desktop` reconhecido pelo `GlobalShortcuts` portal (sem override em `~/.local/share/applications/`), funciona sem `sudo` e respeita a opção de autostart XDG. *(Validado na Fase 6; [PHASE6_AUDIT.md](PHASE6_AUDIT.md).)*
- [x] **AC-32 (Aprovação final):** todos os critérios acima verificados com resultados reais (sem afirmações não testadas) e aprovados explicitamente pelo usuário após revisão de diff e uso real. *(Aprovado em 2026-12-28 — QuickWrite v0.1.0 concluído.)*

