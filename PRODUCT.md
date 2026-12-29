# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

- **Hoje**: um desenvolvedor em reuniões corporativas (Teams, Meet, Zoom) no Windows, com o Claude Code instalado e logado. Usa o app durante a reunião, com a atenção na conversa, e depois dela, para consultar o que ficou combinado.
- **Depois**: POs e colegas não técnicos do mesmo time. A interface já deve servir a quem não conhece terminal, Obsidian nem Claude Code. A distribuição depende de autenticação por chave de API, ainda não implementada.

## Product Purpose

Grava a reunião (microfone + áudio do sistema), transcreve na própria máquina, extrai resumo, decisões, tarefas, prazos, pendências de terceiros e dúvidas em aberto com o Claude, e salva tudo em Markdown. Depois responde perguntas sobre as reuniões citando o trecho de origem.

Existe para que a pessoa participe da reunião sem anotar e, dias depois, recupere quem prometeu o quê e para quando.

Sucesso: parar a gravação gera a nota sem outra ação; cada item da nota leva ao trecho que o originou; o app não pesa nem aparece durante a reunião.

## Positioning

- **Leve e discreto vem primeiro.** Quando promessas brigam, esta vence: mora na bandeja, gasta pouca memória, o painel fica fora do compartilhamento de tela no Windows, os atalhos das ações ao vivo só existem durante a gravação.
- Transcrição local: o áudio não sai da máquina. Ao Claude vai o texto, pelo login que o usuário já tem, e o recorte de tela quando o usuário pede "Explicar tela".
- A memória é do usuário: um arquivo Markdown por reunião, legível e editável no Obsidian. O Markdown é a fonte da verdade; o índice é derivado e reconstruível.
- Nada sem origem: item extraído cujo bloco de origem não existe é rejeitado; o chat diz "não encontrei nas notas" em vez de inventar.

## Operating Context

- Janela principal (1180×760, mínimo 820×520): lista de reuniões em pastas e subpastas, nota aberta (resumo, itens, transcrição) e a coluna do Copiloto (chat, briefing do dia, configuração).
- Painel flutuante durante a gravação, sempre no topo: "Sugerir resposta" e "Explicar tela", com resposta em streaming.
- Bandeja do sistema: iniciar, indicador de gravação; `--hidden` abre só na bandeja.
- Ciclo: gravar (só por clique ou atalho) → pausar/retomar/descartar → parar → transcrição → extração → nota salva na pasta configurada.
- Importação de gravações existentes (precisa de `ffmpeg`).
- Primeiro uso guiado pelo chat: teste de áudio, pasta das notas, download do modelo de transcrição (~640 MB).
- Usado junto com: Obsidian (notas, plugin Tasks), Claude Code (login e conectores MCP), apps de reunião.
- Windows é o alvo de validação; Linux (GNOME Wayland) é o ambiente de desenvolvimento, com painel degradado aceito; macOS compila e não foi validado.

## Capabilities and Constraints

- Duas trilhas: microfone = "Eu", sistema = "Outros". Sem diarização por pessoa.
- Transcrição ao vivo durante a gravação; a nota reaproveita essa transcrição ao parar.
- Chat com busca nas notas e citação `[[nota#^bloco]]`; a interface marca citação que não resolve.
- Configuração pelo chat, com confirmação e desfazer. Confirmação é um diálogo do app: mudança de configuração, segredo e escrita externa nunca se aplicam sem ele.
- Segredos no cofre do sistema. Conectores MCP reaproveitam os do Claude Code.
- Briefing diário e lembretes (contagem local de itens vencendo, sem chamar o modelo).
- Contexto de tela periódico é opt-in e vira só texto na nota.
- Sem rede: grava e transcreve; extração e chat falham com mensagem clara e podem ser refeitos.
- Interface em pt-BR. Tema claro e escuro seguem o sistema.
- Interface em Svelte 5 + Vite, CSS puro, sem biblioteca de componentes; dependência nova só com necessidade. CSP restrita: sem fontes, imagens ou scripts externos.
- Termos fixos: reunião, nota, resumo, decisões, tarefas, pendências de terceiros, dúvidas em aberto, transcrição, Copiloto (o agente), painel, briefing, conectores, glossário, Ajustes.
- Metas de peso: ≤ 100 MB de RAM em repouso, ≤ 250 MB gravando.
- **Em aberto**: autenticação por chave de API (pré-requisito para entregar ao time); assinatura de código e atualização automática.

## Brand Commitments

- Nome: **Copilot** (produto e janela); "Copiloto" é o agente dentro do app. Definitivo.
- Ícones atuais em `src-tauri/icons/` são definitivos, incluindo `rec.png` (bandeja gravando).
- Voz: pt-BR direto, frases curtas, sem jargão técnico nem entusiasmo; erros dizem o que houve e o que fazer.

## Evidence on Hand

- Dados de exemplo da interface: `ui/src/mock.ts` (roda no navegador com `cd ui && bun run dev`).
- Notas reais de teste: `dev-vault/`.
- Medições de RAM, latência e transcrição: `docs/MEDICOES.md`. Decisões: `PLANO.md`.
- Não há depoimentos, números de uso, preço nem material de divulgação. Não inventar.

## Product Principles

1. **A reunião vem antes do app.** Nada rouba foco, tecla ou atenção enquanto a pessoa conversa.
2. **Tudo tem origem.** Sem trecho de origem, a informação não entra na nota nem na resposta.
3. **A nota é do usuário.** Markdown legível fora do app; o app nunca é o único jeito de ler.
4. **Nada se aplica sozinho.** Gravar começa por ação explícita; mudanças e escritas externas pedem confirmação.
5. **Falha clara, trabalho preservado.** Erro explica e deixa refazer; gravação nunca se perde por queda.

## Accessibility & Inclusion

WCAG 2.2 AA em todo trabalho de interface: contraste, operação completa por teclado, foco visível, leitor de tela e respeito a `prefers-reduced-motion`, nos temas claro e escuro.
