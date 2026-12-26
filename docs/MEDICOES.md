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
| A5.2 | Pausar, retomar, descartar | código pronto · **não exercitado no app real** |
| A5.3 | Parar gera a nota sozinho | ok (autoteste no build de release) |
| A5.4 | Nota abre no Obsidian com links funcionando | **não verificado** |
| A5.5 | Chat cita e o clique mostra o trecho | ok com dados de exemplo no navegador · resposta com citação ok no app real |
| A5.6 | Sem rede: transcreve e avisa | código pronto · **não testado sem rede** |

Não consigo clicar numa janela nativa daqui. A interface foi exercitada no navegador com dados de exemplo; o app real, pelo autoteste (`COPILOT_SELFTEST`), que confirmou que a janela carregou e leu as notas pelo IPC real.

## 4. Achados que mudam o plano

1. **Latência da Fase 2 parece viável sem chave de API**: 440 a 650 ms de primeiro token com sessão aquecida pelo SDK.
2. **A webview é o maior custo de RAM**, não o Rust nem o agente. Manter o app na bandeja com a janela fechada é o que segura o repouso.
3. **O instalador depende do Claude Code instalado.** Embutir custaria 311 MB.
4. **Parakeet confirmado como padrão** nesta CPU; Whisper turbo é 5 a 8× mais lento e usa o dobro de RAM.
5. **O `touch` não invalida o cache do cargo nesta versão**: medições de build incremental precisam de mudança real no arquivo.
