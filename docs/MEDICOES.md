# Fase 1 — prova e medições (2026-12-25)

Máquina: notebook Intel i5-8350U (4 núcleos, 2017, sem GPU dedicada), 30 GB de RAM, Ubuntu 26.04, GNOME 50 em Wayland, PipeWire 1.6.2. **Tudo abaixo foi medido no Linux. Nada foi executado em Windows ou macOS ainda.**

## 1. O que foi provado, e com quê

| Etapa | Prova | Entrada usada |
|---|---|---|
| Captura das duas trilhas | Tom de 1 kHz tocado e gravado pelo loopback: 1.000 Hz medidos, nível estável, 0 erros de stream | Tom sintético |
| Transcrição em pt-BR | 3 min de leitura humana transcritos (trecho abaixo) | LibriVox, domínio público: *O Alienista*, cap. 11 |
| Ao vivo (prévia da Fase 2) | Texto 1,2 a 1,8 s depois do fim de cada fala | Mesma leitura, pelo alto-falante |
| App de ponta a ponta | Gravar → transcrever → extrair → nota salva → chat com citação, no build de release, com a janela real | Mesma leitura, 42 s |
| Extração de tarefas e prazos | Tarefas com responsável e prazo calculado, pendência de terceiro, dúvida em aberto | **Transcrição escrita à mão** de uma reunião fictícia (texto, não áudio) |

**Limite desta prova:** não houve gravação de uma reunião de verdade, com várias pessoas e jargão em inglês. O áudio real usado é leitura de literatura, sem tarefas; a extração de tarefas foi provada com texto. A gravação de uma reunião sua, no Windows, é o que falta para fechar o item 4 do pedido.

Durante os testes o microfone esteve aberto e captou fala do ambiente; uma dessas falas entrou em uma nota de teste em `dev-vault/` (pasta fora do git). O modo `probe live` não grava arquivo.

### Transcrição (Parakeet TDT v3, áudio real)

```
[00:00:09] Outros O alienista de Machado de Assis.
[00:00:12] Outros Capítulo 11 O Assombro de Itaguaí
[00:00:17] Outros E agora prepare-se o leitor para o mesmo assombro em que ficou a vila, ao saber um dia, que os loucos da Casa Verde iam todos ser postos na rua.
[00:00:27] Outros Todos? Todos. É impossível. Alguns sim, mas todos. Todos. Assim o disse ele no ofício, que mandou hoje de manhã a Câmara.
[00:01:43] Outros Quinto que, tratando de descobrir a verdade científica, não se poupia a esforços de toda a natureza, esperando da Câmara igual dedicação.
```

Erros vistos em 3 min: "Dio Alienista" (de O Alienista), "molestas" (moléstias), "poupia" (poupava), "falto" (fausto).

### Nota gerada pelo app (gravação de 42 s)

```markdown
---
tipo: reuniao
data: 2026-12-25
inicio: "21:13"
duracao_min: 1
---
# Leitura de "O alienista", de Machado de Assis – Capítulo 11

## Resumo
A gravação não traz uma reunião de trabalho, e sim a leitura em voz alta do início do capítulo 11 de "O alienista" [...] Não houve decisões, tarefas ou pendências.

## Transcrição

**[00:00:02] Outros:** O alienista de Machado de Assis. ^s1
```

O modelo não inventou tarefas onde não havia.

### Extração sobre a reunião fictícia (`sidecar/test.ts`)

Entrada: "Então move pra quinta. Eu atualizo o runbook e reviso o pull request do rollback até sexta." / "A Marina fica de mandar as credenciais do ambiente de homologação até amanhã." Reunião datada de terça, 22/12/2026.

| Tipo | Texto | Responsável | Prazo | Origem |
|---|---|---|---|---|
| Tarefa | Atualizar o runbook. | Eu | 2026-12-25 | s32 |
| Tarefa | Revisar o pull request do rollback. | Eu | 2026-12-25 | s32 |
| Pendência | Mandar as credenciais do ambiente de homologação. | Marina | 2026-12-23 | s33 |
| Dúvida | Quem aprova a janela de manutenção? | — | — | s34, s35 |

### Pergunta respondida pelo chat, com citação

Pelo app real, sobre a nota gravada:

> **O que o alienista comunicou à Câmara?**
> O alienista comunicou à Câmara, por ofício, que **todos os loucos da Casa Verde seriam postos na rua** `[[Reuniões/2026-12-25 2057 …#^s3]]` `[[…#^s4]]`. […] A transcrição para aí, no meio da frase. […] Não encontrei nas notas o resto do ofício.

Pergunta fora do conteúdo ("Qual foi o orçamento aprovado para a migração do data center?"): "Não encontrei isso nas notas."

## 2. Medições

### Memória (build de release, soma da árvore de processos, RSS)

| Estado | Medido | Meta | |
|---|---|---|---|
| Repouso, só bandeja, recém-aberto | **81 MB** (PSS 47 MB) | ≤ 100 MB | ok |
| Repouso, só bandeja, depois de uma reunião | **127 MB** | ≤ 100 MB | **acima** |
| Repouso, janela aberta | 447 MB (PSS 207 MB) | — | WebKitGTK: 190 + 50 MB |
| Gravando, sem janela | **84 MB** | ≤ 250 MB | ok |
| Gravando, janela aberta | 457 MB | ≤ 250 MB | **acima**, por causa da webview |
| Pico transcrevendo (processo do app) | **1.009 MB** | ≤ 1,6 GB | ok |
| Agente ativo (sidecar + `claude`) | +300 MB (77 + 136 a 219) | — | encerra após 5 min sem uso |

- Fechar a janela libera o processo de conteúdo da webview (190 MB); o processo de rede (50 MB) fica.
- Sem `malloc_trim`, o app ficava em 379 MB depois de transcrever. Com ele, 127 MB. Os ~45 MB que sobram são estado do motor de transcrição; para zerar, a transcrição teria que rodar em processo separado.

### Build

| O quê | Tempo |
|---|---|
| Debug limpo, app completo | 8min13s |
| Release limpo (LTO thin) + pacote .deb | 7min27s + 14 s |
| Incremental debug: mudança no app | 5,5 a 8,1 s |
| Incremental debug: mudança na `store` → app | 5,5 s |
| Incremental debug: mudança na `audio` → `stt` + `probe` | **44,5 s** (meta 15 s: **acima**) |
| Incremental release | 2min25s |
| UI (`vite build`) | 1,9 s |
| Sidecar (`bun build --compile`) | 1,2 s |

O build limpo usou 220% de CPU em 8 núcleos lógicos: o gargalo não foi investigado. O incremental da `audio` é lento porque ela é otimizada em debug e o `probe` liga o motor de transcrição estático.

### Tamanho

| Artefato | Tamanho |
|---|---|
| Pacote `.deb` | **52,3 MB** |
| Binário do app | 40,3 MB |
| Sidecar compilado | 91,8 MB (quase todo runtime do Bun) |
| Modelo de transcrição (baixado no 1º uso) | 643 MB |
| Claude Code que viria embutido pelo SDK (**não** embutido) | 311 MB |

### Transcrição (E2: mesmos 3 min de áudio, 2 trilhas)

| Modelo | Velocidade | Pico de RAM | Qualidade no trecho |
|---|---|---|---|
| **Parakeet TDT v3 int8** (padrão) | **6,4 a 9,6× tempo real** | 964 MB | Pontuação e maiúsculas boas; errou "Dio Alienista" |
| Whisper small int8 | 1,5× | 1.120 MB | Mais erros: "Rápido 11 de um alienista", "Asombro de Taguaí", "molestres" |
| Whisper turbo int8 | 1,2× | 2.037 MB | Palavras equivalentes ao Parakeet; sem pontuação em vários trechos |

Os dois Whisper rodaram com outro build em paralelo, então a velocidade real deles é um pouco melhor. A ordem não muda. Fala lida e limpa não mede jargão nem conversa sobreposta: **o padrão deve ser confirmado com áudio seu.**

### Tempo até o primeiro token

| Caminho | Frio | Aquecido |
|---|---|---|
| Chamada única, sem ferramentas, Haiku 5.5 (o caminho de "sugerir resposta") | 1.040 a 1.790 ms | **440 a 650 ms** |
| Chamada única, sem ferramentas, Sonnet 5.6 | 1.330 ms | 650 a 1.090 ms |
| Chat com busca nas notas, Opus 5.6 | 5,1 a 8,2 s | 2,8 a 5,4 s |
| Subida do agente (`init` do SDK) | 540 ms (binário do SDK) · 1.020 ms (`claude` instalado) | — |

Prévia da Fase 2: 1,8 s do fim da fala até o texto + ~0,5 s do Haiku aquecido ≈ **2,3 s** entre o atalho e o primeiro token, dentro da meta de 3 s. É soma de duas medições separadas, não uma medição do fluxo completo.

No chat, o primeiro texto só sai depois das chamadas de ferramenta. Trocar o modelo de chat para Sonnet 5.6 em **Ajustes** deve reduzir esse tempo; não medi.

### Outros

- Extração de uma reunião curta: 6 s, US$ 0,02 de referência de API (no login do CLI, consome o limite do plano).
- Pipeline do app para 42 s de gravação: 12,6 s (transcrição + extração).
- Estalo do microfone ao acordar: rms 0,5 no primeiro segundo. Os primeiros 0,5 s de cada trilha são silenciados (`WARMUP` em `crates/audio`).
- No PipeWire o nível do loopback acompanha o volume do sistema (medido: 0,69 do sinal com volume em 69%).

## 3. Critérios de aceite

| | Critério | Estado |
|---|---|---|
| A0.1 | `cargo build` no Linux | ok |
| A0.2 | `query()` com o login do CLI | ok no Linux · **Windows pendente** |
| A1.1 | Captura no Linux, 0 erros | ok |
| A1.2 | Captura no Windows, fone e caixa de som | **pendente (você roda)** |
| A1.3 | Silêncio com duração correta | ok no Linux (o PipeWire entrega silêncio; o preenchimento por relógio só é exercitado no WASAPI) |
| A1.4 | Segmentos com timestamp, velocidade e RAM | ok |
| A1.5 | Modo ao vivo com atraso medido | ok: mediana 1,8 s |
| A2.1 | Comparação de modelos | ok com áudio público · **falta áudio seu** |
| A3.1–A3.4 | Ida e volta, busca sem acento, edição manual, reconstrução do índice | ok (teste automático) |
| A4.1–A4.4 | Extração com origem real, streaming com citação, "não encontrei", encerra ao fechar o stdin | ok, no fonte e no sidecar compilado |
| A5.1 | Gravar só por ação explícita; indicador na janela e na bandeja | código pronto; indicador da janela visto com dados de exemplo · **bandeja não conferida visualmente** |
| A5.2 | Pausar, retomar, descartar | ok no app real: 10 s gravados com 5 s de pausa no meio geraram WAV de 10,01 s; descartar apagou a pasta do áudio |
| A5.3 | Parar gera a nota sozinho | ok (autoteste no build de release) |
| A5.4 | Nota abre no Obsidian com links funcionando | **não verificado** |
| A5.5 | Chat cita e o clique mostra o trecho | ok com dados de exemplo no navegador · resposta com citação ok no app real |
| A5.6 | Sem rede: transcreve e avisa | ok, com a rede do agente bloqueada por proxy inválido: nota salva só com a transcrição em 8,2 s, aviso com o motivo, chat devolve erro, e "Extrair de novo" recuperou a nota com a rede de volta |

Não consigo clicar numa janela nativa daqui. A interface foi exercitada no navegador com dados de exemplo; o app real, pelo autoteste (`COPILOT_SELFTEST`), que confirmou que a janela carregou e leu as notas pelo IPC real.

## 4. Achados que mudam o plano

1. **Latência da Fase 2 parece viável sem chave de API**: 440 a 650 ms de primeiro token com sessão aquecida pelo SDK.
2. **A webview é o maior custo de RAM**, não o Rust nem o agente. Manter o app na bandeja com a janela fechada é o que segura o repouso.
3. **O instalador depende do Claude Code instalado.** Embutir custaria 311 MB.
4. **Parakeet confirmado como padrão** nesta CPU; Whisper turbo é 5 a 8× mais lento e usa o dobro de RAM.
5. **Sem rede, o agente levava 184 s para desistir** (10 tentativas do CLI) e devolvia o erro de API como resposta normal. Corrigido: `CLAUDE_CODE_MAX_RETRIES=2` e leitura de `is_error`; agora falha em 8 s com o motivo.
6. **O `touch` não invalida o cache do cargo nesta versão**: medições de build incremental precisam de mudança real no arquivo.

---

# Fase 2 — ações ao vivo (2026-12-25)

Iniciada antes da validação da Fase 1 no Windows, por decisão sua. **Tudo abaixo foi medido no Linux (GNOME Wayland), onde painel sempre no topo, atalhos globais e exclusão do compartilhamento não existem.** Essas três partes estão escritas e compilam, mas nunca rodaram no sistema para o qual foram feitas.

## O que foi provado

Entrada: reunião sintética de 22 s (voz `piper` pt-BR tocada pelo alto-falante), terminando em "quando sai o deploy da API de pagamentos e quem está com o runbook?". Memória: uma nota de reunião anterior com a decisão e as tarefas.

| Etapa | Resultado |
|---|---|
| Transcrição ao vivo dentro do app | Falas chegam durante a gravação; ao parar, a nota sai em 4 a 8 s (só a extração) |
| Sugerir resposta | Achou a pergunta, corrigiu "Homebook" → runbook pelo glossário, respondeu pela memória com fontes |
| Explicar tela | Leu uma imagem de erro de pipeline e ligou ao que estava sendo dito na reunião |
| Pergunta de acompanhamento | Respondeu na mesma conversa |
| Registro na nota | Seção "Ações do copiloto" com as três ações e o recorte anexado |

Resposta sugerida (memória limpa):

> Pergunta: Quando sai o deploy da API de pagamentos e quem está com o runbook?
> Resposta: O deploy está previsto para quinta, 24/12, conforme combinado na reunião anterior. O runbook e a revisão do rollback ficaram comigo, com entrega até sexta. Quanto à janela de manutenção, ainda preciso confirmar quem aprova.
> Fontes: `[[Reuniões/2026-12-22 1000 Deploy da API de pagamentos#^s32]]` …

## Latência (pedido → primeiro token no painel)

| Ação | Processo novo a cada ação | Sessão única, acordada no início da gravação |
|---|---|---|
| Sugerir resposta | 3.420 ms | **561 a 584 ms** |
| Explicar tela | 1.641 ms | **653 ms** |
| Acompanhamento | 475 ms | 489 ms |

Modelo: Haiku 5.5, esforço baixo. O tempo é medido a partir do pedido, que é o que o atalho dispara. Antes disso existe o fechamento da fala: a pergunta só entra na transcrição ~1,8 s depois que a pessoa para de falar. Atalho apertado antes disso responde sem a pergunta.

## Memória durante a gravação

| | Fase 1 | Fase 2 (transcrição ao vivo ligada) |
|---|---|---|
| App | 84 MB | 1.027 MB (modelo carregado a reunião inteira) |
| Agente | — | 232 MB (86 + 146) |
| Painel (webview) | — | 222 MB |
| **Total** | **84 MB** | **1.503 MB** |

É o preço das ações ao vivo. Desligar "Transcrever durante a reunião" em Ajustes volta ao comportamento da Fase 1.

## Qualidade: o que observei

- **A resposta varia entre rodadas.** Em uma delas o modelo escreveu "quarta, 24/12" onde a memória dizia quinta. Esforço baixo no Haiku troca precisão por velocidade; subir o esforço ou usar Sonnet 5.6 em "modelo para ações ao vivo" é o ajuste a testar.
- **Notas parecidas disputam a busca.** Com notas de teste contendo a mesma pergunta "em aberto", a resposta virou "ainda não tenho a data". A busca é BM25 sobre as duas últimas falas dos outros; não prioriza decisões sobre dúvidas.
- **Voz sintética erra o inglês** ("Azul e DevOps", "Homebook"), o que reproduz o problema de jargão. O glossário corrigiu na resposta e na nota.

## Não verificado

| Item | Estado |
|---|---|
| Painel sempre no topo, sem roubar foco | Escrito (`always_on_top`, `focused(false)`). Não testável no GNOME Wayland |
| Painel fora do compartilhamento de tela | Escrito (`content_protected`). Só tem efeito no Windows |
| Atalhos globais | Escritos com `tauri-plugin-global-shortcut`. No Wayland o app avisa e não registra |
| Colisão dos atalhos padrão | Não achei Ctrl+Shift+F7/F8/F9 nas listas de Teams e Zoom; Slack e Meet não confirmados. IntelliJ e Visual Studio usam essas teclas, por isso "sugerir" e "explicar" só ficam registrados durante a gravação |
| Recorte de tela no Windows | Escrito via `ms-screenclip:` + PowerShell, **sem nunca ter sido executado** |
| Recorte de tela no Linux | Escrito via portal; exige clicar no seletor do sistema, o que não consigo fazer daqui. O caminho da imagem até a explicação foi testado com um PNG pronto |
| Painel real | Conferido no navegador com dados de exemplo; a janela nativa não |
| Voz humana em reunião real | Não. Só voz sintética e leitura de literatura |

---

# Fase 3 — configuração pelo agente, conectores, briefing (2026-12-25)

Medido no Linux. A confirmação do usuário foi respondida automaticamente nos testes do app (chave que só existe no build de debug); os diálogos foram conferidos no navegador com dados de exemplo.

## O que foi provado

| Pedido | Resultado |
|---|---|
| "Troca o modelo das ações ao vivo para o Sonnet 5.6 e adiciona Kubernetes ao glossário" | Agente leu a configuração, propôs, o núcleo aplicou após a confirmação e gravou o histórico |
| "Desfaz essa mudança" | Configuração voltou ao estado anterior |
| "Conecta meu Azure DevOps" | Achou o servidor `ado` do seu Claude Code, propôs o conector e, na mesma conversa, relatou: conectado, 44 ferramentas. Nenhuma ferramenta dele foi chamada |
| Token colado no chat | Não foi repassado ao núcleo nem usado; o agente abriu o campo seguro |
| Segredo no cofre do sistema | Ida e volta no GNOME Keyring, com o segredo de teste apagado no fim |
| Escrita em sistema externo (conector de teste) | Leitura passou direto; `create_ticket` pediu confirmação; com a recusa, nada foi criado e o agente não insistiu |
| Briefing de hoje | "Vence hoje: atualizar o runbook" e "Marina: credenciais, 2 dias de atraso", cada um com a origem; agenda relatada como não conectada |
| Primeiro uso | O agente explica o app e espera o usuário antes de testar o áudio |
| Lembretes | Contagem correta (2 itens vencendo até hoje); aviso no máximo uma vez por dia |

Um teste meu pedia "um modelo mais rápido, pode ser o Sonnet"; o agente manteve o Haiku, que já é o mais rápido. Reescrevi o pedido.

## Como a confirmação de escrita externa decide

Ferramenta de conector cujo nome indica só leitura (`get`, `list`, `search`, `read`…) e não contém verbo de escrita passa direto. Todo o resto pede confirmação, e na dúvida pergunta. É uma regra por nome, não pelo que a ferramenta faz de verdade: um servidor MCP que escreva dentro de uma ferramenta chamada `list_x` passaria. "Sempre permitir esta ferramenta" grava a escolha em `trusted_tools`.

## Defeito corrigido

Depois da primeira mudança de configuração o agente anunciava a ação seguinte e não a executava. Ao recarregar os conectores eu substituía a lista inteira de servidores, derrubando as ferramentas do próprio app. A recarga agora envia a lista completa.

## Não verificado

| Item | Estado |
|---|---|
| Conectores da conta Claude (`claude_connectors`: Gmail, Agenda, Drive) | Escrito; **nunca ligado em teste** |
| Conector HTTP com token no cabeçalho | Escrito; só o caminho stdio foi testado |
| Usar de verdade as ferramentas do Azure DevOps (criar work item de uma tarefa) | Não. Só a conexão foi testada, para não escrever no seu ADO |
| Notificação do sistema para lembretes | A contagem foi conferida; não vi o aviso na tela |
| Diálogos de confirmação e de segredo na janela nativa | Conferidos no navegador com dados de exemplo |
| Teste de áudio e de recorte de tela dentro do primeiro uso | Só o primeiro turno da conversa guiada |
| Cofre no Windows (Credential Manager) e no macOS (Keychain) | Não |

---

# Fase 4 — tela como contexto e o que mais agrega (2026-12-25)

## O que entrou e por quê

| Adição | Justificativa |
|---|---|
| **Contexto de tela periódico** (pedido seu) | O que está no slide muitas vezes não é dito em voz alta. Desligado por padrão; só roda durante uma gravação que você iniciou |
| **Sugerir resposta espera a fala fechar** | Medido na Fase 2: a pergunta só entra na transcrição ~1,8 s depois do fim da fala. Atalho apertado antes respondia sem ela |
| **Importar gravação** | Permite validar com uma reunião real gravada em outro lugar (Teams, celular) sem depender do Windows. É o caminho mais curto para fechar a maior pendência da Fase 1 |
| **Descarte em dois cliques** | O botão usava `confirm()` da webview, que eu nunca vi funcionar na janela nativa |

## O que ficou de fora, e por quê

| Ideia | Motivo |
|---|---|
| Separar os "Outros" por pessoa (diarização) | Custa CPU e RAM o tempo todo. Sem uma reunião real transcrita, não sei se o ganho compensa |
| Glossário que aprende com suas correções | Exige detectar o que você editou em cada nota. Hoje dá para pedir ao copiloto "coloca X no glossário" |
| Título da reunião vindo da agenda | Depende do conector de agenda, que não foi ligado em teste |

## Contexto de tela: como funciona e o que foi provado

A cada intervalo (30 s por padrão) o app captura a tela inteira, reduz a uma miniatura 32×18 em tons de cinza e compara com a anterior. Só quando mudou a imagem vai ao modelo rápido, que devolve até duas frases. A nota guarda o texto; a imagem fica na pasta da sessão e some com o áudio bruto.

Teste com três quadros prontos (dois iguais, um diferente) no lugar da captura real:

```
## Tela
- [00:00:00] Slide "Cronograma do deploy": homologação na quarta, 23/12; produção na quinta, 24/12, às 22h; responsável pelo runbook: Adan.
- [00:00:12] Slide "Riscos" com dois itens: "Rollback ainda não foi testado" e "Janela de manutenção sem aprovador".
```

- O quadro repetido não foi enviado.
- A resposta sugerida passou a dizer "quinta, 24/12, **às 22h**": o horário só existia no slide.
- A extração recebe as descrições como contexto; as origens dos itens continuam sendo falas.

Custo de referência: tela de 1920×1080 = 2.691 tokens. No pior caso (tela muda a cada 30 s), 120 capturas por hora ≈ US$ 0,03 no Haiku 5.5.

## Espera da fala

Com o pedido feito no instante em que a pergunta terminava, a sugestão veio com a pergunta certa; primeiro token em 1.210 ms (inclui a espera), contra 561 ms quando a fala já estava transcrita. A espera é de no máximo 3 s e só acontece se houve som do sistema nos últimos 1,5 s.

## Importar gravação

Arquivo de 22 s convertido pelo `ffmpeg` e transformado em nota em 10,6 s. Arquivo inexistente devolve "o ffmpeg não conseguiu ler". Limites: precisa do `ffmpeg` instalado; como há uma trilha só, todas as falas entram como "Outros"; data e hora da nota são as da importação.

## Não verificado

| Item | Estado |
|---|---|
| Captura real da tela inteira | **Nenhuma das três plataformas.** No Linux o portal pede uma permissão que eu não consigo conceder daqui; Windows (PowerShell) e macOS (`screencapture`) nunca rodaram |
| Escala de tela no Windows | O PowerShell não é DPI-aware: acima de 100% a imagem sai menor que a tela. Anotado no código |
| Limiar de "a tela mudou" | Testado com imagens sintéticas. Relógio, cursor e vídeo da chamada podem gerar capturas demais; o limiar é uma constante ajustável |
| Privacidade da captura | A tela inteira vai para a API quando muda, inclusive o que não é da reunião (chat, e-mail aberto). Por isso é opt-in |
| Importar formatos de vídeo | Só WAV foi importado |
| Botões novos na janela nativa | Conferidos por compilação e checagem de tipos, não por clique |
