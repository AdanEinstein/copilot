---
name: Copilot
description: Copiloto de reuniões. Grava, transcreve na máquina e guarda a nota com a origem de cada item.
colors:
  paper: "#f6f5f2"
  sheet: "#ffffff"
  ink: "#1f2328"
  ink-muted: "#605e58"
  rule: "#e3e1dc"
  control-edge: "#85827b"
  logo-coral: "#ef4444"
  coral-text: "#c42121"
  selection-tint: "#e4e2dc"
  hover-tint: "#ecebe6"
  citation-highlight: "#fff3c4"
typography:
  title:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "20px"
    fontWeight: 650
    lineHeight: 1.3
  dialog-title:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.5
  reading:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.6
  body:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "12px"
    fontWeight: 600
    lineHeight: 1.5
    letterSpacing: "0.06em"
  meta:
    fontFamily: 'system-ui, -apple-system, "Segoe UI", sans-serif'
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  sm: "4px"
  md: "6px"
  lg: "8px"
  xl: "10px"
  pill: "12px"
spacing:
  xs: "4px"
  sm: "6px"
  md: "10px"
  lg: "14px"
  xl: "20px"
  xxl: "28px"
components:
  button:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "5px 11px"
  button-hover:
    backgroundColor: "{colors.hover-tint}"
  button-primary:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.paper}"
    rounded: "{rounded.md}"
    padding: "5px 11px"
  button-danger:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.coral-text}"
    rounded: "{rounded.md}"
    padding: "5px 11px"
  button-small:
    typography: "{typography.meta}"
    padding: "2px 8px"
    height: "24px"
  input:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "6px 9px"
  citation-chip:
    backgroundColor: "{colors.selection-tint}"
    textColor: "{colors.ink}"
    typography: "{typography.meta}"
    rounded: "{rounded.pill}"
    padding: "0 8px"
    height: "24px"
  list-row-selected:
    backgroundColor: "{colors.selection-tint}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "6px 9px"
  dialog:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    rounded: "{rounded.xl}"
    width: "560px"
---

# Design System: Copilot

## Overview

**Creative North Star: "A Folha de Ata"**

A interface é papel de ata. A nota da reunião ocupa a folha clara no centro; a barra, a lista e o Copiloto ficam no tom de papel recuado em volta dela. O texto vem primeiro, e todo item extraído carrega a marca de onde saiu: um horário clicável que leva à fala.

As cores da janela são as três da logo: a tinta escura, o papel claro e o coral do ponto. Tinta e papel fazem quase tudo. O coral aparece pouco e sempre como na logo, em forma de ponto: o pingo do botão de gravar e o ponto de gravação. O botão principal de cada contexto é a placa da logo, tinta com texto em papel. Não há gradiente, sombra de enfeite nem ilustração. O que desenha a tela são os estados: gravando, em pausa, gerando a nota, confirmação armada, item escolhido. Durante a reunião o app não se mexe além do ponto de gravação.

Os temas claro e escuro são a mesma folha em duas luzes, escolhidos pelo sistema. Os valores do cabeçalho deste arquivo são os do tema claro; o par escuro de cada um está em `ui/src/app.css` e em `.impeccable/design.json`.

**Key Characteristics:**
- Folha de leitura clara no centro, apoio recuado em volta.
- Fonte do sistema, uma família só.
- As três cores da logo: tinta, papel e coral.
- Coral raro: só o pingo de gravação. Botão principal em tinta.
- Movimento só para mudança de estado.

## Colors

Neutros quentes de papel e um coral, tirados da logo.

### Primary
- **Coral da Logo** (#ef4444, igual nos dois temas): o pingo da logo. É o ponto de gravação e o pingo do botão de gravar; colore a caixa marcada, o cursor de texto e a seleção. Nunca preenche botão: em área grande, com texto por cima, o mesmo hex lê como vermelho e deixa de parecer a logo. Sobre a placa clara do botão principal no tema escuro, o pingo usa o vermelho do kit para fundo claro (#dc2626).
- **Coral de Texto** (#c42121; no escuro #f87171): o coral com contraste para texto. Nome "Eu" na transcrição, ação irreversível já armada e mensagem de erro.

### Neutral
- **Papel** (#f6f5f2; no escuro #1b1c1e): fundo recuado da barra, da lista e do Copiloto. É o papel das barras da logo.
- **Folha** (#ffffff; no escuro #232528): superfície de leitura da nota e fundo de todo controle.
- **Tinta** (#1f2328; no escuro #e6e4df): texto e anel de foco. É o fundo da logo.
- **Tinta Apagada** (#605e58; no escuro #a6a39c): rótulos de seção, metadados, dicas.
- **Pauta** (#e3e1dc; no escuro #34373b): divisórias entre regiões.
- **Borda de Controle** (#85827b; no escuro #7b7e83): contorno de botão, campo e caixa.
- **Tinta de Escolha** (#e4e2dc; no escuro #34373b): linha escolhida na lista, fundo da citação, botão "Copiloto" aberto.
- **Tinta de Passagem** (#ecebe6; no escuro #2e3034): fundo do botão sob o cursor.
- **Marca-texto** (#fff3c4; no escuro #4a3f12): a fala de origem logo depois do salto da citação.

### Named Rules
**A Regra do Coral Raro.** O coral é um ponto, como na logo, nunca uma área. Em cada contexto há no máximo um botão principal, em tinta: "Gravar reunião" parado, "Parar e gerar nota" gravando, "Retomar" em pausa, "Salvar", "Enviar", "Confirmar". Escolha, citação e passagem do cursor são neutras.

**A Regra do Perigo sem Cor.** A marca é vermelha, então vermelho não pode ser o aviso de perigo. O gatilho de uma ação destrutiva ("Descartar", "Apagar", "Gerar de novo") é um botão comum. O que protege é o nome da consequência e os dois cliques. Só a ação já armada ("Apagar o áudio", "Substituir") leva Coral de Texto, por no máximo dez segundos.

**A Regra da Pauta.** Pauta separa regiões e não delimita controle. Tudo em que se clica ou digita leva Borda de Controle, com 3:1 ou mais sobre Papel e sobre Folha. A exceção é a linha da lista de reuniões, que não tem borda e mostra o estado pelo fundo.

**A Regra do Foco em Tinta.** O anel de foco é da cor do texto, nunca coral: um campo com contorno vermelho parece um campo com erro.

## Typography

**Body Font:** fonte do sistema (`system-ui`, com "Segoe UI" no Windows).

Uma família só, em tamanhos fixos. A hierarquia vem de tamanho, peso e da Tinta Apagada, nunca de uma segunda fonte.

### Hierarchy
- **Title** (650, 20px, 1.3): título da nota e do estado vazio. Quebra equilibrada.
- **Dialog title** (600, 16px): título de diálogo. É a pergunta que o usuário responde; nunca em maiúsculas.
- **Reading** (400, 15px, 1.6, até 70 caracteres por linha): resumo, itens e transcrição dentro da nota.
- **Body** (400, 14px, 1.5): controles, lista, chat.
- **Label** (600, 12px, 0.06em, maiúsculas, Tinta Apagada): rótulo de seção, legenda de grupo.
- **Meta** (400, 12px): datas, horários, dicas. Horários com algarismos tabulares.

### Named Rules
**A Regra dos 12.** Nenhum texto abaixo de 12px.

## Layout

Barra no topo com 56px de altura mínima, a mesma em todos os estados. Abaixo, três colunas: lista (22% da janela, entre 180px e 230px), nota (o que sobra) e Copiloto (31% da janela, entre 300px e 360px). As divisórias se arrastam (ou andam 16px com as setas): a largura escolhida vale até dois cliques a devolverem ao padrão, e a nota nunca fica com menos de 320px. Divisória: 8px para pegar, com um traço de 3px em Borda de Controle sob o ponteiro e em Tinta com o foco.

Abaixo de 1000px de largura o Copiloto começa fechado e a nota fica com a largura toda; o botão "Copiloto" da barra abre e fecha a coluna em qualquer largura. Nessa faixa os medidores de nível perdem o rótulo e, com o descarte armado, a barra esconde "Copiloto" e "Ajustes" para caber a decisão.

A nota tem margem interna de 20px no topo e 28px nas laterais, e todo bloco dentro dela para em 70 caracteres. Ritmo de espaço: 4, 6, 10, 14, 20 e 28px; 20px acima de um rótulo de seção, 6px abaixo.

Botão não encolhe nem quebra linha. A posição de cada botão da barra é a mesma em qualquer largura, e é isso que mantém "Manter" exatamente sobre o gatilho que ele substitui.

O painel flutuante (440×340) tem cabeçalho compacto, área de resposta em 15px e campo de acompanhamento no rodapé.

## Elevation & Depth

Plano. A profundidade vem da diferença entre Papel e Folha e das linhas de Pauta. Sombra só em quem flutua sobre o conteúdo.

### Shadow Vocabulary
- **Diálogo** (`0 12px 40px rgb(0 0 0 / 0.28)`): só o diálogo modal, sobre o véu `rgb(0 0 0 / 0.45)`.
- **Volta do salto** (`0 2px 8px rgb(0 0 0 / 0.18)`): só o botão "Voltar" preso ao topo da nota.

## Shapes

Cantos discretos e constantes: 6px em botão e campo, 8px em caixa de confirmação e balão do usuário, 10px no diálogo, 4px na linha da transcrição, 12px (pílula) na citação. Bordas de 1px. Os únicos círculos são o ponto de gravação (10px) e o anel de pausa, como o ponto da logo.

## Components

### Buttons
- **Padrão**: Folha, Borda de Controle, 6px de canto, 5px 11px. Sob o cursor, Tinta de Passagem; pressionado, Pauta; desabilitado, 50% de opacidade.
- **Primário**: Tinta com texto em Papel (no tema escuro, o inverso). Um por contexto.
- **Gravar**: o primário em peso 600, com o pingo em Coral da Logo à esquerda. É a logo virada em botão: placa de tinta, texto de papel, pingo coral.
- **Destrutivo armado**: o padrão com texto em Coral de Texto. Só existe depois do primeiro clique.
- **Pequeno**: 12px, 2px 8px, 24px de altura mínima. Ações da nota, lista e rodapés de apoio.
- **Foco**: contorno de 2px em Tinta com 2px de afastamento, em todo elemento focável.

### Confirmação em dois cliques (assinatura)
Ação destrutiva não abre diálogo. O gatilho, um botão comum, dá lugar ao par "Manter" + ação nomeada ("Apagar o áudio", "Substituir"). "Manter" tem no mínimo 100px e ocupa o lugar do gatilho: um duplo clique não apaga nada. O foco vai para "Manter". Esc ou 10 segundos desarmam, e o foco volta ao gatilho.

### Citation chip (assinatura)
Pílula em Tinta de Escolha com texto em Tinta, 12px, 24px de altura. Na nota mostra o horário da fala; no chat e no painel, a palavra "origem". O clique é o salto da citação: a nota rola até a fala, a linha acende em Marca-texto por cerca de dois segundos e apaga sozinha, e um botão "Voltar" fica preso ao topo.

### Inputs
Folha com Borda de Controle, 6px de canto, 6px 9px. Marcador de exemplo em Tinta Apagada. Rótulo acima do campo, em 13px, com dica em 12px abaixo. O campo do chat cresce com o texto; Enter envia e Shift+Enter quebra a linha. Caixa marcada em Coral da Logo.

### List rows
Linha da lista de reuniões e dos resultados de busca: sem borda, 6px 9px. Sob o cursor, Tinta de Passagem; a escolhida, Tinta de Escolha com `aria-current`.

Pasta: `<details>` nativo com a mesma linha, em peso 600, a seta à esquerda e a contagem de reuniões à direita em Meta. O conteúdo recua junto de um fio de Pauta. Pastas vêm antes das reuniões, em ordem alfabética.

Ações da pasta: dois botões de ícone de 24px (nova pasta aqui dentro, renomear) aparecem por cima da contagem quando o ponteiro ou o foco está na linha; o de nova pasta também fica no título da lista. O nome é digitado no lugar da linha, com "Criar" ou "Salvar", "Cancelar" e, na pasta vazia, "Apagar pasta". Ícone só em máscara SVG na cor do texto, sempre com `aria-label` e `title`.

Arrasto: a reunião arrastada esmaece a 50%; a pasta que vai recebê-la ganha Tinta de Escolha e contorno tracejado, e a fechada se abre depois de 0,7s. O título da lista vira "Soltar fora das pastas". O caminho pelo teclado é "Mover para pasta", na nota.

Seleção: "Selecionar", ao lado do título da lista, troca a linha por uma caixa com rótulo; "Cancelar" ocupa o mesmo lugar. A caixa da pasta marca tudo o que há dentro e, com só uma parte marcada, mostra um traço. "Copiar contexto (N)" ocupa a largura da lista, é um botão comum e fica preso ao topo, com o título, quando a lista rola. Esc sai da seleção.

### Recording indicator
Ponto de 10px em Coral da Logo que pulsa (opacidade, 1,2s) enquanto grava. Em pausa vira um anel de 2px em Tinta Apagada, sem preenchimento. Ao lado, o estado em negrito e o cronômetro em algarismos tabulares.

### Dialogs
`<dialog>` nativo e modal: 560px, Folha, 10px de canto, título em 16px, corpo que rola e rodapé sempre à vista com as ações à direita. Ajustes agrupa os campos em "Notas", "Durante a reunião", "Atalhos" e "Ferramentas sempre permitidas"; "Modelos" fica recolhido.

### Chat
A fala do usuário é um balão em Folha com borda de Pauta, recuado 40px. A resposta do Copiloto é texto corrido sobre o Papel, sem caixa.

## Do's and Don'ts

### Do:
- **Do** usar o Coral da Logo (#ef4444) só em forma de ponto, sobre tinta ou papel, como na logo.
- **Do** manter um só botão principal por contexto.
- **Do** usar Borda de Controle (#85827b) em todo controle e Pauta (#e3e1dc) só em divisória.
- **Do** dar a cada estado uma forma além da cor: texto, anel, fundo ou rótulo "Erro:".
- **Do** escrever o nome da consequência no botão destrutivo: "Apagar o áudio", não "Sim".
- **Do** devolver o foco a quem abriu um diálogo ou armou uma confirmação.
- **Do** respeitar `prefers-reduced-motion`: o ponto fica aceso e o destaque da citação fica até o Esc.

### Don't:
- **Don't** usar o Coral da Logo (#ef4444) em texto: para texto existe o Coral de Texto (#c42121).
- **Don't** preencher botão com coral nem pintar de coral o gatilho de uma ação destrutiva, a linha escolhida, a citação ou o anel de foco.
- **Don't** acrescentar uma segunda cor de destaque: as cores da janela são as da logo.
- **Don't** pôr ilustração, gradiente ou sombra decorativa na janela.
- **Don't** usar emoji ou glifo Unicode no lugar de ícone.
- **Don't** descer de 12px nem acrescentar uma segunda família de fonte.
- **Don't** deixar botão encolher ou quebrar linha na barra.
- **Don't** abrir diálogo modal para confirmar ação destrutiva: use a confirmação em dois cliques.
