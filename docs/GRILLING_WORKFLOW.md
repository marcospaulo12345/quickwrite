# Fluxo de trabalho com `/grill-me`

## Objetivo

Usar o comando nativo `/grill-me` do Antigravity para esclarecer decisões antes de executar mudanças.

## Sessão inicial: descoberta do produto

1. Abra uma conversa nova no Antigravity com a pasta do QuickWrite como workspace.
2. Inicie com `prompts/01-kickoff-grill-me.md`.
3. Responda uma pergunta por vez. Não aceite automaticamente a recomendação: peça alternativas ou explique sua preferência quando necessário.
4. Peça para o agente explorar o ambiente/repositório quando a resposta puder ser verificada tecnicamente.
5. Se surgir uma decisão técnica que dependa de pesquisa, peça evidências e fontes atuais.
6. Ao final, peça os documentos especificados no prompt.
7. Revise os documentos. Corrija qualquer decisão que não represente o que você quis dizer.
8. Só considere a descoberta concluída quando você escrever explicitamente que aprovou.

## Sessões de implementação

Para cada entrega:
1. Defina um resultado pequeno e verificável.
2. Inicie uma nova sessão com `/grill-me` e o prompt de `prompts/02-feature-grill-me.md`.
3. Deixe o agente questionar requisitos, casos de borda, riscos e testes.
4. Exija uma proposta de arquivos afetados e plano de execução.
5. Aprove explicitamente o plano antes de permitir alterações.
6. Acompanhe a implementação e revise o diff.
7. Exija testes executados e resultado real.
8. Faça commit somente depois da revisão.

## Controle de escopo

- Uma entrega por vez.
- Não misturar refatorações não relacionadas.
- Não adicionar dependências sem justificativa e aprovação.
- Não alterar decisões registradas sem explicar impacto e pedir aprovação.
- Se aparecer uma decisão nova, pausar e resolvê-la antes de continuar.
- Se uma tarefa ficar grande, dividi-la em entregas menores.

## O que o `/grill-me` não substitui

A entrevista não é uma garantia de segurança nem prova de qualidade. Você ainda precisa revisar código, permissões, comandos, dependências, testes e alterações no Git.
