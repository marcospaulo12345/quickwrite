# QuickWrite — starter kit

Este pacote contém o material inicial para conduzir o desenvolvimento do QuickWrite no Google Antigravity usando somente o comando nativo `/grill-me`.

## O que é o QuickWrite

Um aplicativo desktop pessoal para reduzir o esforço de escrita no computador:

- corrigir português;
- traduzir português para inglês natural, especialmente prompts técnicos;
- melhorar e organizar prompts.

O fluxo desejado é selecionar texto, acionar um atalho e receber o texto processado no lugar do original, sempre que o ambiente permitir. O primeiro ambiente-alvo é Ubuntu Linux.

## Importante: decisões ainda não aprovadas

Tauri 2, Rust, React, Ollama e APIs externas são hipóteses iniciais, não decisões fechadas. A entrevista deve validar:

- se a substituição automática é viável no ambiente Linux usado;
- quais sessões gráficas (Wayland/X11) precisam ser suportadas;
- qual estratégia de clipboard/atalhos funciona de forma confiável;
- quais modelos locais cabem no hardware disponível;
- se e como usar provedores externos gratuitos;
- quais dados podem sair do computador.

Não implemente nada antes de concluir e aprovar a descoberta e a especificação.

## Como começar

1. Crie um repositório Git chamado `quickwrite`.
2. Extraia o conteúdo deste pacote na raiz do repositório.
3. Abra a pasta no Antigravity.
4. Abra uma conversa nova no agente.
5. Copie o conteúdo de `prompts/01-kickoff-grill-me.md` e envie.
6. Responda às perguntas do `/grill-me` uma por vez.
7. Quando a entrevista terminar, revise os documentos gerados e aprove-os explicitamente.
8. Só então comece a implementação, uma entrega pequena por vez, usando o modelo de tarefa em `prompts/02-feature-grill-me.md`.

## Como invocar no Antigravity

Digite `/grill-me` no campo de mensagem, seguido do objetivo da entrevista. O Antigravity apresenta uma pergunta por vez e uma recomendação para você avaliar.

Para a primeira sessão, use o prompt de `prompts/01-kickoff-grill-me.md`.

## Regra de segurança do processo

O agente não deve:

- começar a programar durante a entrevista inicial;
- instalar dependências ou executar comandos destrutivos sem autorização;
- tratar hipóteses deste documento como decisões aprovadas;
- enviar texto para serviços externos sem consentimento explícito;
- afirmar que algo foi testado sem executar o teste.

## Estrutura

```text
quickwrite/
├── docs/
│   ├── PRODUCT_BRIEF.md
│   ├── GRILLING_WORKFLOW.md
│   ├── DECISIONS.md
│   └── ROADMAP.md
├── prompts/
│   ├── 01-kickoff-grill-me.md
│   ├── 02-feature-grill-me.md
│   └── 03-review-and-approve.md
└── README.md
```
