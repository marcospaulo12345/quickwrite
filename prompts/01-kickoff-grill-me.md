# Primeira sessão — descoberta completa do QuickWrite

/ grill-me

Quero iniciar o projeto QuickWrite. Faça uma entrevista aprofundada comigo antes de qualquer implementação.

## Contexto do produto

Leia `docs/PRODUCT_BRIEF.md`, `docs/GRILLING_WORKFLOW.md`, `docs/DECISIONS.md` e `docs/ROADMAP.md`.

O QuickWrite deve reduzir o esforço para:

1. corrigir erros de português causados por digitação rápida;
2. escrever prompts em inglês sem precisar redigir diretamente em inglês;
3. melhorar prompts técnicos para ferramentas de IA.

Minha entrada preferida é teclado. Quero priorizar processamento local, mas aceito considerar APIs gratuitas como alternativa. O primeiro ambiente-alvo é meu Ubuntu Linux. Vou desenvolver usando o Antigravity e quero manter controle sobre decisões e alterações.

## Como conduzir a entrevista

- Faça somente uma pergunta por vez.
- Apresente sua recomendação junto com cada pergunta e explique brevemente o motivo.
- Explore cada resposta antes de mudar para outro assunto.
- Questione minhas suposições; não concorde só para agradar.
- Identifique ambiguidades, casos de borda, riscos, dependências e alternativas.
- Quando algo puder ser descoberto inspecionando o repositório ou o ambiente, investigue em vez de me perguntar.
- Para afirmações sobre compatibilidade, bibliotecas, APIs e limitações atuais, pesquise documentação oficial e apresente fontes.
- Não trate tecnologias sugeridas no Product Brief como decisões aprovadas.
- Mantenha visível uma lista de decisões resolvidas e pendentes.
- Não faça uma lista enorme de perguntas de uma vez.

## Tópicos que precisam ser cobertos

1. Problema principal e prioridade entre as três operações.
2. Fluxo de uso com e sem texto selecionado.
3. Aplicativos em que precisa funcionar.
4. Atalhos, conflitos e personalização.
5. Comportamento de substituição, clipboard e recuperação em caso de falha.
6. Ubuntu, Wayland/X11 e limitações do sistema.
7. Qualidade esperada de correção, tradução e melhoria de prompts.
8. Preservação de blocos de código, identificadores e formatação.
9. Modelo local, hardware, desempenho e experiência offline.
10. APIs externas gratuitas, privacidade, consentimento e limites.
11. Configurações, armazenamento e logs.
12. Segurança, permissões, atualização e distribuição.
13. Escopo exato do MVP e funcionalidades adiadas.
14. Critérios objetivos de aceitação e definição de pronto.

## Limite desta primeira sessão

NÃO escreva código.
NÃO inicialize frameworks.
NÃO instale dependências.
NÃO execute comandos que alterem o sistema.
NÃO crie uma implementação antes da minha aprovação.

Quando todas as decisões importantes estiverem resolvidas, pare a entrevista e proponha gerar/atualizar estes documentos:

- `docs/PRODUCT_BRIEF.md`: visão e requisitos aprovados;
- `docs/ARCHITECTURE.md`: componentes, responsabilidades, fluxos e integrações;
- `docs/DECISIONS.md`: decisões aprovadas, alternativas e justificativas;
- `docs/ROADMAP.md`: fases, entregas e dependências;
- `docs/ACCEPTANCE_CRITERIA.md`: critérios verificáveis do MVP;
- `docs/RISKS.md`: riscos, mitigação e questões ainda abertas.

Antes de escrever os documentos, apresente um resumo das decisões para minha confirmação. Depois de gerar os documentos, não comece a programar. Aguarde minha aprovação explícita.
