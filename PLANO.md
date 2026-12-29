# Copilot de reuniões — plano (v1, 2026-12-25)

Status: **aprovado em 2026-12-25; Fase 1 implementada**. Resultados em [docs/MEDICOES.md](docs/MEDICOES.md).

**Fase 2 iniciada em 2026-12-25**, antes da validação no Windows: transcrição ao vivo, painel, atalhos, "sugerir resposta" e "explicar tela" estão implementados e medidos no Linux. Painel sempre no topo, atalhos globais, exclusão do compartilhamento e recorte de tela no Windows estão escritos e não testados. Detalhes no fim de [docs/MEDICOES.md](docs/MEDICOES.md).

Decisões da Fase 2:

- **Uma sessão do agente por reunião**, acordada no início da gravação, em vez de um processo por ação: primeiro token caiu de 3,4 s para 0,6 s.
- **Recorte de tela pelo seletor nativo** de cada sistema (portal no Linux, `screencapture` no macOS, `ms-screenclip:` no Windows), sem sobreposição própria.
- **Atalhos das ações ao vivo só durante a gravação**, para não roubar teclas de IDE fora das reuniões.
- **Ao parar, a nota reaproveita a transcrição ao vivo** em vez de transcrever de novo.

**Fase 4 implementada em 2026-12-25**: contexto de tela periódico (opt-in, só texto na nota), espera da fala antes de sugerir resposta e importação de gravações. Diarização por pessoa, glossário que aprende e título vindo da agenda ficaram de fora, com os motivos em [docs/MEDICOES.md](docs/MEDICOES.md).

**Fase 3 implementada em 2026-12-25**: configuração pelo chat com confirmação e desfazer, segredos no cofre do sistema, conectores MCP, primeiro uso guiado, briefing e lembretes. Decisões:

- **Conectores reaproveitam o Claude Code**: um conector `claude-code` aponta para um servidor MCP já configurado lá, sem copiar comando nem credencial. Servidores novos entram como `stdio` ou `http`, com o usuário informando comando ou URL; o agente não inventa pacotes.
- **Confirmação é do núcleo, não do agente**: mudança de configuração, segredo e escrita externa viram um diálogo do app. O modelo não tem como aplicar nada sem ele.
- **Conectores trocam com a conversa aberta** (`setMcpServers`), sem perder o histórico.
- **Lembrete é contagem local** de itens vencendo, sem chamar o modelo.

**Revisão de interface em 2026-12-26**, a partir da crítica e do audit guardados em `.impeccable/`. Produto em [PRODUCT.md](PRODUCT.md), sistema visual em [DESIGN.md](DESIGN.md). Decisões:

- **Seletor de arquivo pelo `tauri-plugin-dialog`, chamado só do Rust** (`import_pick`): sem pacote JS e sem permissão na interface. O plugin troca `window.alert` e `window.confirm` da webview por chamadas que a interface não tem permissão de fazer: a interface não usa nenhum dos dois.
- **Marcar tarefa edita uma linha do Markdown** (`item_set_done`), sem regenerar a nota: o que o usuário escreveu à mão fica byte a byte.
- **Busca na lista usa o índice FTS5 que já existia** (`notes_search`), sem sincronizar a cada tecla.
- **Diálogos são `<dialog>` nativos** (`showModal`): foco preso e fundo inerte sem código próprio. O Esc continua tratado pela janela, para a tecla segurada não fechar dois.
- **Copiloto recolhível**: abaixo de 1000 px de largura ele começa fechado e a nota fica com a largura toda; o botão "Copiloto" abre e fecha em qualquer largura.
- **O botão principal é a placa da logo**: tinta com texto em papel, e o coral do pingo (`#ef4444`) só em ponto. O coral chegou a preencher o botão principal, com o mesmo hex da logo, mas em área grande e com texto escuro por cima lia como vermelho e não conversava com a logo; texto branco sobre ele fica em 3,76:1. Como a marca é vermelha, perigo não tem cor: o gatilho de uma ação destrutiva é um botão comum, e só a ação já armada leva texto coral. O anel de foco é da cor do texto, para um campo em foco não parecer um campo com erro.
- **Ícone na barra do Linux**: no Wayland a janela não carrega ícone, e o GNOME procura uma entrada `.desktop` com `StartupWMClass` igual ao id que o app anuncia (`copilot`, medido com `WAYLAND_DEBUG`). O pacote instalado traz a sua. Aberto direto de `target/`, o app grava a entrada e o ícone em `~/.local/share`: o binário de release vira o lançador "Copilot" do menu de aplicativos (`copilot.desktop`); o de desenvolvimento fica fora do menu (`copilot-dev.desktop`). Com o pacote instalado o app não grava nenhuma das duas: a entrada do pacote já serve, e outra duplicaria o "Copilot" no menu. Sem `enableGTKAppId`: o id passaria a ser o identificador do app, que não bate com o nome da entrada do pacote. O ícone do arquivo no gerenciador de arquivos não muda: binário de Linux não carrega ícone.

Publicação, decidida em 2026-12-26:

- **O GitHub só empacota o que esta máquina não consegue**: o workflow `release` gera o `.exe` do Windows e o `.dmg` do macOS (Apple Silicon) e nada mais. Testes (`scripts/check.sh`) e pacotes do Linux rodam aqui, em `scripts/release.sh`, que cria a release e dispara o workflow. Ele não roda em push nem em pull request.
- **Disparo manual na `main`, com a tag como entrada**: cache de build criado por uma tag não é visto pela tag seguinte; rodando na `main`, o cache do Rust serve de uma release para a outra.
- **macOS com assinatura ad-hoc** (`signingIdentity: "-"`) e `Info.plist` com as chaves de microfone e de áudio do sistema. Sem conta de desenvolvedor da Apple o usuário ainda precisa liberar o app no primeiro uso. Segue não validado em máquina real.
- **Página de divulgação em `docs/`**, servida pelo GitHub Pages direto da `main`, sem etapa de build.
- **Atalho do `.deb` com o caminho inteiro** (`Exec=/usr/bin/copilot`, modelo em `src-tauri/copilot.desktop`): o GitHub Copilot CLI instala outro `copilot` em `~/.local/bin`, que pode vir antes no PATH. O modelo entra só no `.deb`, por `--config` em `scripts/release.sh`: o AppImage reaproveita o modelo do `.deb` e o lançador dele executa o `Exec` ao pé da letra (medido na 0.2.1: `Error executing '/usr/bin/copilot'`). No terminal, `copilot` segue podendo cair no CLI do GitHub.
- **Atualização pelo próprio app** (0.3.0, `tauri-plugin-updater`): ao abrir a janela o núcleo consulta o `latest.json` da release mais recente; "Atualizar agora" baixa, confere a assinatura, instala e reabre. Vale para o instalador do Windows, o `.app`, o AppImage e o `.deb` (este com o pedido de senha do sistema, via `pkexec`). Um binário aberto de `target/` não se atualiza. Da 0.2.0 à 0.2.2 o app só avisava e abria o download: o atualizador tinha ficado de fora por pedir chave e artefatos extras, e entrou quando o aviso sozinho se mostrou pouco prático.
- **Chave de assinatura das atualizações**: par minisign gerado pelo CLI do Tauri, sem senha. A pública está em `tauri.conf.json`; a privada fica fora do repositório, em `~/.tauri/copilot.key` nesta máquina e no segredo `TAURI_SIGNING_PRIVATE_KEY` do GitHub. Perder a privada quebra a atualização automática de quem já instalou.
- **A release só vira "latest" quando está inteira**: `scripts/release.sh` a cria fora do "latest"; o job `manifest` do workflow monta o `latest.json` com as assinaturas das plataformas que deram certo e só então a marca. Na 0.2.2 a release ficou 25 minutos como "latest" sem `.exe` nem `.dmg`.

Desvios em relação ao texto abaixo, decididos durante a implementação:

- **Sem `rubato`**: o resample para 16 kHz é um FIR + interpolação linear de ~40 linhas na crate `audio`, com teste. Uma dependência (e três transitivas) a menos.
- **Descartar não espera a transcrição ao vivo**: a thread dela é marcada, larga o áudio que falta e termina sozinha. Antes o descarte esperava o download do modelo no primeiro uso (medido com download simulado de 20 s: 16,4 s → 0,17 s). O download é um por vez (trava em `stt::fetch`), para a gravação seguinte não disputar o mesmo arquivo.
- **O modelo de transcrição baixa ao abrir o app** (e ao trocar de modelo nos ajustes), em segundo plano, em vez de na primeira gravação (2026-12-26). Sem rede, a gravação tenta de novo como antes. No Windows, `curl`, `tar` e `ffmpeg` rodam sem janela de console: o `curl` deixava um terminal aberto o download inteiro.
- **Falas ao vivo passam pelo mesmo filtro da nota** (2026-12-29): o painel mostrava cada trecho cru, e com caixa de som o eco dos outros no microfone aparecia como "Eu"; a nota saía certa porque a deduplicação só rodava no fim. Agora o núcleo manda ao painel as três últimas falas já filtradas e em ordem, e o trecho do microfone que se sobrepõe a uma fala dos outros ainda aberta espera ela fechar; o que terminou antes de eles começarem aparece na hora. Custo: quem fala por cima dos outros só aparece no painel quando eles pausam (até ~12 s).
- **Pastas de reuniões são pastas de verdade** dentro de `Reuniões/` (2026-12-29), sem campo no frontmatter nem tabela no índice: o Obsidian vê a mesma árvore, e renomear ou mover por fora do app entra no próximo `sync`. "Mover para pasta" cria a que não existir; "Gerar de novo" mantém a nota na pasta dela. Dentro de cada pasta a ordem é por data e hora, da mais nova para a mais antiga ou o contrário (`oldest_first`, em Ajustes).
- **Pastas se cuidam na própria lista** (2026-12-29): criar, renomear, apagar a vazia e arrastar reunião, sem passar pela nota. A lista passou a vir do disco (`folders_list`), porque pasta recém-criada ainda não tem nota. Apagar usa `remove_dir`, que recusa pasta com qualquer coisa dentro. `Reuniões/anexos` não aparece nem aceita reunião: as notas apontam para as imagens dela pelo caminho. O arrasto é o HTML5 nativo, sem biblioteca; por isso a janela principal tem `dragDropEnabled: false`, sem o que o WebView2 do Windows não o entrega à página. Arrasta-se uma reunião por vez, e pastas não se arrastam.
- **Larguras da lista e do Copiloto ajustáveis** (2026-12-29): guardadas na janela (`localStorage`), como as pastas abertas, e não na configuração. A nota fica com pelo menos 320px; se falta espaço, quem cede é o Copiloto.
- **Copiar contexto para um agente de fora** (2026-12-29): "Selecionar", na lista, marca reuniões e pastas (a pasta leva as subpastas), e "Copiar contexto" põe na área de transferência o caminho absoluto, o resumo e os itens de cada uma. Transcrição, tela e ações do copiloto não vão no texto, só o caminho do arquivo onde estão: crescem com a duração, e uma pasta inteira não caberia na conversa. Consequência: um chat sem acesso ao disco só vê o resumo e os itens. A cópia usa a API da própria webview, sem plugin; a escrita começa no clique, com o texto por vir, porque o WebKit pode recusá-la depois de um `await`.
- **Pausar para o relógio** da sessão, em vez de avançá-lo: os timestamps da nota batem com a posição no WAV.
- **Pausa mínima do VAD em 0,8 s** (era 0,4 s): trechos maiores corrigiram erros em palavras isoladas. Custa ~0,4 s de atraso no modo ao vivo.
- **`[profile.dev.package."*"] opt-level = 2` saiu**: levou o build limpo a 8min37s. Só a crate `audio` é otimizada em debug.
- **O instalador não embute o Claude Code**: o binário que vem no SDK tem 311 MB. O sidecar compilado usa o `claude` já instalado (testado com o CLI 2.1.323).
- **Sem `tauri-plugin-shell`**: o sidecar é um `std::process::Command` com pipes; o executável empacotado se chama `copilot-agent`.
- **Autoteste no app** (`COPILOT_SELFTEST`) e **`--hidden`** (inicia só na bandeja) foram acrescentados para verificar e medir pelo caminho real.

Fontes consultadas hoje: docs do Claude Agent SDK (code.claude.com/docs/en/agent-sdk), docs da plataforma Claude (modelos, preços, visão), crates.io/GitHub de cada crate citada. O que não foi confirmado está marcado como **[medir]** ou **[não confirmado]**.

---

## 1. Suas respostas e o que elas mudam

| Pergunta | Resposta | Consequência |
|---|---|---|
| Onde acontecem as reuniões | Windows, roda `.exe` livre | Windows é o alvo de validação. Você compila e roda o protótipo lá (um comando) e me cola a saída. Linux/GNOME Wayland fica como ambiente de dev, com painel degradado aceito (seção 5.3). |
| Acesso ao Claude | **Claude CLI** (login já existente na máquina) | O sidecar usa o login do Claude Code instalado. Nenhuma chave guardada pelo app na Fase 1. Três ressalvas abaixo. |
| Fone | Às vezes caixa de som | Duas trilhas separadas (microfone = você, sistema = outros) + deduplicação simples por texto e horário. Sem cancelamento de eco por enquanto. |

Ressalvas do "Claude CLI" (preciso que você saiba antes de aprovar):

1. **Distribuição**: a doc do SDK diz que, sem aprovação prévia da Anthropic, produto de terceiro não pode oferecer login do claude.ai. Uso seu, na sua máquina, com o seu login: a doc não trata esse caso explicitamente. Para entregar a POs e colegas, o caminho suportado é chave de API (ou Bedrock/Foundry). Por isso a autenticação fica como uma única decisão de configuração (`auth = cli | api_key`), não espalhada no código.
2. **Dados corporativos**: o texto das reuniões trafega sob os termos do plano dessa conta, não sob um contrato de API da empresa. Vale conferir com a política da sua empresa.
3. **Latência ao vivo (Fase 2)**: sem chave de API não existe o atalho de chamar a Messages API direto. "Sugerir resposta" passa obrigatoriamente pelo SDK com sessão pré-aquecida (`startup()`). Se o tempo até o primeiro token não fechar, a saída é trocar para chave de API.

Também **[medir no passo E0]**: o SDK 0.3.358 traz seu próprio binário do Claude Code; o CLI instalado aqui é 2.1.323. Vou confirmar que o binário do SDK enxerga o login do CLI no Linux e no Windows. Se não enxergar, aponto `pathToClaudeCodeExecutable` para o `claude` do sistema.

## 2. Padrões que assumi (diga se algum estiver errado)

- **Pasta da memória**: configurável. Em desenvolvimento e teste uso `./dev-vault` dentro do projeto; não escrevo no seu vault real sem você apontar para ele.
- **Atalho global**: fica para a Fase 2 (junto com o painel). Fase 1 inicia por botão e pelo ícone da bandeja.
- **Separação de falantes**: Fase 1 entrega "Eu" e "Outros" pelas duas trilhas. Diarização dos "Outros" por pessoa fica para a Fase 4.
- **Áudio bruto**: WAV 16 kHz mono por trilha (≈115 MB/h cada), apagado 7 dias depois da nota gerada. Prazo configurável.
- **Transcrição na Fase 1**: roda ao parar a gravação, não durante. O mesmo estágio aceita áudio ao vivo (seção 4.3).
- **Idioma da interface**: pt-BR.
- **Sem assinatura de código, sem auto-update** na Fase 1.
- **macOS**: código escrito para compilar, **não validado** (não tenho Mac). Riscos na seção 5.1.
- **Meta de latência (Fase 2)**: atalho → primeiro token em até 3 s. Na Fase 1 meço o equivalente no chat.

## 3. Bloqueios do ambiente (resolver antes do E1)

- ~~`rustc` local é 1.88~~ **Resolvido em 2026-12-25**: `rustc` 1.101.0 ativo. Ele vem do **asdf** (`~/.asdf/shims`), que está antes do rustup no `PATH`. O rustup desta máquina tem `nightly` como padrão e `stable` em 1.100.1, mas fica sombreado. Por isso a versão é fixada em dois arquivos: `.tool-versions` (asdf, esta máquina) e `rust-toolchain.toml` (rustup, Windows).
- ~~Faltam pacotes de sistema~~ **Resolvido em 2026-12-25**: os seis pacotes abaixo estão instalados.

```bash
sudo apt install libwebkit2gtk-4.1-dev libpipewire-0.3-dev libasound2-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev
```

- No Windows: `rustup` + "Build Tools for Visual Studio" (C++), `bun`, e o Claude Code logado.
- Disco local: 40 GB livres. Modelo de transcrição (~700 MB) e `target/` (alguns GB) cabem.

Aprovar o plano autoriza estes downloads: toolchain Rust, crates/pacotes npm, libs pré-compiladas do `sherpa-onnx`, modelo Parakeet + Silero VAD (releases do k2-fsa, com checagem de sha256), e um áudio de teste pt-BR de licença livre se você não gravar um.

---

## 4. Stack detalhada

### 4.1 Workspace

```
copilot/
  Cargo.toml              # workspace
  rust-toolchain.toml     # fixa 1.101 (rustup, Windows)
  .tool-versions          # fixa 1.101 (asdf, Linux de dev)
  .cargo/config.toml      # linker por SO
  crates/
    audio/    # cpal: microfone + loopback, resample 16 kHz mono, barramento, WAV
    stt/      # sherpa-onnx: VAD + ASR → segmentos com timestamp
    store/    # notas Markdown, índice SQLite FTS5, config
    probe/    # binário CLI: protótipo de captura e medições (1º entregável)
  src-tauri/  # app Tauri fino: comandos, bandeja, ciclo de vida do sidecar
  sidecar/    # TypeScript: Agent SDK, prompts, ferramentas
  ui/         # Svelte 5 + Vite, CSS puro
```

Quatro crates de biblioteca/CLI + o app. `audio`, `stt` e `store` compilam e testam sem Tauri, então o ciclo de desenvolvimento do núcleo não paga o custo da webview. A crate de captura de tela (`screen`) nasce na Fase 2; não crio vazia agora.

### 4.2 Crates e por quê

| Área | Escolha | Versão | Observação |
|---|---|---|---|
| App | `tauri` | 2.13.1 | Tauri 3 está em alpha; fora. |
| Áudio | `cpal` | 0.18.2 | Um crate para os 3 SOs: WASAPI loopback (Windows), host PipeWire nativo via feature `pipewire` (Linux), CoreAudio taps (macOS 14.6+). |
| Áudio, plano B | `wasapi` 0.28 / `pipewire` 0.10 | — | Só se o `cpal` falhar no protótipo. Ficam atrás da mesma função do módulo `audio`. |
| Resample | `rubato` | 5.1.1 | 48 kHz → 16 kHz. |
| WAV | `hound` | 3.5.1 | Zero dependências. `flush()` periódico para não perder gravação em queda. |
| Transcrição | `sherpa-onnx` (crate oficial) | 2.0.4 | Baixa libs nativas pré-compiladas: build em segundos, sem CMake/C++. Roda Parakeet **e** Whisper, então trocar de modelo é configuração, não outra dependência. |
| Busca | `rusqlite` (`bundled`) + FTS5 | 0.44.0 | `unicode61 remove_diacritics 2`. Sem embeddings: nesse volume, BM25 + o agente buscando como ferramenta basta. |
| Sidecar | `tauri-plugin-shell` | 2.6.0 | `externalBin` + stdin/stdout. |
| Bandeja | feature `tray-icon` | — | No GNOME depende da extensão AppIndicator (o Ubuntu traz ativa). |
| Agente | `@anthropic-ai/claude-agent-sdk` | 0.3.358, **fixada** | A doc avisa que patch pode quebrar API. |

Não entram na Fase 1: `keyring` (sem chave para guardar no modo CLI), `xcap`/`ashpd` (captura de tela, Fase 2), `tantivy`, embeddings, AEC.

Modelo de transcrição padrão: **Parakeet TDT 0.6b v3 int8** (~640 MB, baixado no primeiro uso). WER 4,96% em português no FLEURS, próximo do Whisper large-v3 (3,88%), e roda ~5× tempo real em CPU equivalente à sua. Whisper large-v3-turbo fica mais lento que tempo real nesta máquina (estimativa: 2 h de áudio ≈ 3,5 h de processamento), então não serve nem para lote confortável, muito menos ao vivo.

### 4.3 Pipeline de áudio (desenhado para a Fase 2)

```
cpal (mic)      ─┐
                 ├─ thread por fonte: mono f32 → resample 16 kHz → PcmChunk{trilha, amostra_inicial, amostras}
cpal (loopback) ─┘                                   │
                                          barramento com assinantes
                                           ├─ gravador WAV        (Fase 1)
                                           ├─ medidor de nível    (Fase 1, indicador na UI)
                                           └─ stt ao vivo         (Fase 2: só mais um assinante)

stt:  fluxo de PcmChunk → Silero VAD → trechos de fala (2–10 s) → ASR → Segment{trilha, t0, t1, texto}
```

O estágio `stt` consome um **fluxo de `PcmChunk`** e não sabe se ele vem de arquivo ou do barramento ao vivo. Na Fase 1 o fluxo vem dos WAV depois de parar; na Fase 2 vem do barramento. A captura não muda. Para isso não ficar só na promessa, o `probe` já tem um modo `live` na Fase 1 que liga o `stt` ao barramento e mede o atraso (critério A1.5).

Detalhes que mordem:

- **Loopback WASAPI fica mudo quando nada toca**: não chegam pacotes. O `audio` preenche silêncio pelo relógio para os timestamps não escorregarem.
- **Timestamps** saem do índice absoluto de amostra desde o início da sessão. Deriva entre os dois dispositivos em 2 h: **[medir]**; deixo um ajuste de offset por trilha na config.
- **Pausar** corta gravação e avança o relógio; **descartar** apaga a pasta da sessão.
- **Deduplicação (caixa de som)**: segmento do microfone é descartado se o texto bate (similaridade de tokens acima de um limiar) com um segmento do sistema na janela de ±2 s. Heurística ingênua; o teto dela é fala simultânea. Limiar configurável. Se incomodar, AEC entra depois.

### 4.4 Memória: Markdown + índice

Um arquivo por reunião, legível e editável no Obsidian:

```markdown
---
tipo: reuniao
data: 2026-12-25
inicio: "14:30"
duracao_min: 47
participantes: [Eu, Outros]
---
# Alinhamento do deploy

## Resumo
...
## Decisões
- Deploy passa para quinta. ([14:42](#^s31))
## Tarefas
- [ ] Atualizar o runbook — @Eu 📅 2026-12-30 ([14:44](#^s35))
## Pendências de terceiros
- [ ] Fulano envia as credenciais de homologação ([14:51](#^s52))
## Dúvidas em aberto
- Quem aprova a janela de manutenção? ([14:55](#^s60))
## Transcrição
**[00:12:04] Outros:** a gente move o deploy pra quinta então ^s31
**[00:14:10] Eu:** eu atualizo o runbook até segunda ^s35
```

- Cada linha da transcrição tem um id de bloco (`^s31`). Cada item extraído aponta para o bloco de origem: reunião, horário e trecho, clicável no Obsidian.
- Tarefas no formato do plugin Obsidian Tasks (`- [ ]`, `📅`).
- **O Markdown é a fonte da verdade.** O índice (SQLite, fora do vault, na pasta de dados do app) é derivado e reconstruível: tabela FTS5 de blocos + tabela `itens` (tipo, responsável, prazo, status, origem). A tabela `itens` existe porque "o que vence esta semana?" é filtro por data, não busca textual. Reindexa por `mtime` ao abrir e depois de cada escrita; edição sua no Obsidian entra no índice.

### 4.5 Protocolo Rust ↔ sidecar

JSON Lines em stdin/stdout, envelope estilo JSON-RPC 2.0, nos dois sentidos. `stderr` é log.

```
→ {"id":1,"method":"hello","params":{"protocol":1}}
→ {"id":2,"method":"extract","params":{"transcript_path":"...","glossary":[...]}}
→ {"id":3,"method":"chat.send","params":{"thread":"t1","text":"o que vence esta semana?"}}
← {"method":"chat.delta","params":{"thread":"t1","text":"Você tem "}}
← {"id":9,"method":"store.search","params":{"query":"deploy","limit":8}}      # sidecar pede ao Rust
→ {"id":9,"result":[{"path":"...","block":"s31","text":"..."}]}
← {"id":3,"result":{"usage":{...},"ttft_ms":840}}
```

- Rust → sidecar: `hello`, `extract`, `chat.send`, `chat.interrupt`, `shutdown`.
- Sidecar → Rust (ferramentas do agente, implementadas no Rust): `store.search`, `store.read`, `store.items`. Fases seguintes acrescentam `config.get/set`, `secret.prompt`, `confirm` sem mudar o envelope.
- Áudio e imagem nunca vão inline: vai o caminho do arquivo.
- O sidecar encerra ao ver EOF no stdin, para não ficar órfão se o app cair.
- Entrada do sidecar é validada no Rust (e vice-versa) contra o esquema: é fronteira de confiança.

### 4.6 Sidecar e uso do SDK

- **Extração**: `query()` com `outputFormat: { type: 'json_schema', schema }`, `tools: []`, `settingSources: []`, `persistSession: false`. Saída JSON (título, resumo, decisões, tarefas com responsável/prazo, pendências de terceiros, dúvidas, cada item com os ids de bloco de origem). O **Rust** renderiza o Markdown por template e **rejeita item cujo bloco de origem não existe**: citação inventada não chega à nota.
- **Chat**: `query()` em modo streaming input, `includePartialMessages: true`, servidor MCP em processo (`createSdkMcpServer`) com três ferramentas: `search_notes`, `read_note`, `list_items`. `tools: []` tira Bash/Write/etc. Instrução de sistema: responder só com o que as ferramentas devolveram, citar `[[nota#^bloco]]`, e dizer "não encontrei nas notas" quando for o caso. A UI confere que cada bloco citado existe e marca os que não existem.
- **Isolamento**: `strictMcpConfig: true`, `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. `persistSession: false` evita cópia das conversas em `~/.claude/projects`. Não mudo `CLAUDE_CONFIG_DIR`, porque isso perderia o login do CLI.
- **Modelos** (configuráveis, dois botões como você pediu):
  - `modelo.qualidade` (extração e chat): `claude-opus-5-6` — $4/$20 por MTok, contexto de 1M. Exige retenção de 30 dias, o que vale para conta sem ZDR.
  - `modelo.ao_vivo` (ações da Fase 2): `claude-haiku-5-5` — o mais rápido da linha, a partir de $0,10/$0,50 por MTok. Confirmo contra `claude-sonnet-5-6` medindo o primeiro token.
  - Referência de custo em API: extrair 1 h de reunião (~25 mil tokens de entrada, ~3 mil de saída) ≈ US$ 0,16 no Opus 5.6. No login do CLI isso consome o limite do plano.
- **Runtime**: em dev, `bun sidecar/src/main.ts` direto (sem etapa de build). Em release, `bun build --compile` gera um executável único com o nome `sidecar-<target-triple>`.

### 4.7 Build

```toml
# .cargo/config.toml
[target.x86_64-pc-windows-msvc]
linker = "rust-lld.exe"          # lld não é padrão no Windows
# Linux x86_64: rust-lld já é o padrão desde o Rust 1.90. Nada a configurar.
# macOS: linker padrão da Apple.

# Cargo.toml
[profile.dev]
debug = "line-tables-only"
[profile.dev.package."*"]
opt-level = 2                    # resample e SQLite em debug ficam usáveis
[profile.release]
lto = "thin"
codegen-units = 1
strip = true
panic = "abort"
```

`sccache` é opcional: se estiver instalado, uso via `RUSTC_WRAPPER`; ajuda em build limpo, não em incremental. `mold` não é necessário com `rust-lld` padrão.

---

## 5. Riscos reais

### 5.1 Captura de áudio do sistema
- **Windows**: caminho mais sólido (WASAPI loopback). Risco: silêncio sem pacotes (tratado em 4.3) e troca de dispositivo no meio da reunião (fone Bluetooth conecta) — Fase 1 detecta e avisa; reabrir o stream sozinho fica para depois.
- **Linux**: o host PipeWire do `cpal` é de junho/2026, ainda recebe correções. Plano B: crate `pipewire` direto.
- **macOS**: taps exigem 14.6+ e a chave `NSAudioCaptureUsageDescription`; sem ela **grava mudo sem erro**. Não validado na Fase 1.
- **`cpal`**: a próxima versão muda a API de loopback. Versão fixada; atualização é tarefa consciente.

### 5.2 Latência da resposta sugerida (Fase 2)
Orçamento estimado nesta CPU: fechar e decodificar o trecho em curso (~1 s para 5 s de fala) + busca FTS (~10 ms) + SDK aquecido + primeiro token do modelo. Tudo **[medir]**; não há número oficial de cold start do SDK. Medidas previstas: sessão pré-aquecida com `startup()` ao iniciar a gravação, ferramentas mínimas, prompt de sistema curto e estável (cache), esforço baixo. A forma exata de desligar o raciocínio pelo SDK é **[não confirmado]**. Agravante: sem chave de API não há rota direta (ressalva 3 da seção 1).

### 5.3 Atalhos globais e painel flutuante
| | Windows | macOS | Linux GNOME Wayland |
|---|---|---|---|
| Atalho global | `RegisterHotKey`; falha clara se ocupado | ok | plugin do Tauri é **só X11**; precisa do portal via `ashpd` (GNOME 48+, você tem o 50) |
| Sempre no topo, sem roubar foco | ok (`WS_EX_NOACTIVATE`) | precisa de `tauri-nspanel` | **não existe** para app comum |
| Esconder do compartilhamento | ok (`WDA_EXCLUDEFROMCAPTURE`) | **ineficaz** no macOS 15+ contra Zoom/Meet/Teams | não existe |

Resposta à sua pergunta: **dá para excluir o painel do compartilhamento no Windows; no macOS atual não dá para confiar; no Linux não dá.** Como suas reuniões são no Windows, sigo.

Armadilha do teclado ABNT2: `Ctrl+Alt+letra` é o mesmo que `AltGr+letra`, e um atalho global em `Ctrl+Alt+Q` sequestraria a digitação de `/`. Padrões candidatos para a Fase 2: `Ctrl+Shift+F8` (sugerir resposta), `Ctrl+Shift+F9` (explicar região), `Ctrl+Shift+F7` (gravar/parar). Confiro contra as listas oficiais de Teams, Meet, Zoom e Slack no início da Fase 2; hoje é **[não confirmado]**.

### 5.4 Peso do sidecar
São **dois processos** (o sidecar e o `claude` que o SDK sobe). Tamanho em disco e RAM não estão documentados: **[medir]**. A doc sugere 1 GiB por agente como ponto de partida, o que conflita com sua prioridade nº 1. Redução: sidecar sobe **sob demanda** e morre após ociosidade (5 min, configurável), então em repouso só existe o núcleo Rust; a janela é destruída ao fechar para a bandeja (há issue aberta no Tauri sobre memória não liberada — medir); usar o `claude` já instalado em vez de embutir outro no instalador.

### 5.5 Custo de imagens (Fases 2 e 4)
Custo = `⌈largura/28⌉ × ⌈altura/28⌉` tokens. Tela 1920×1080 = 2.691 tokens. Captura a cada 30 s por 1 h = 120 imagens ≈ 323 mil tokens: ≈ US$ 1,29 no Opus 5.6, ≈ US$ 0,03 no Haiku 5.5. Controle: recortar região, reduzir para ≤1568 px no lado maior (1.560 tokens), só enviar quadro que mudou, e descrever a imagem uma vez com o modelo rápido, guardando o **texto** na nota.

### 5.6 Qualidade da transcrição em pt-BR
- O Parakeet v3 foi treinado em **português europeu** (aviso do próprio card). Não achei benchmark de pt-BR misturado com inglês.
- Suporte a lista de termos (hotwords) com Parakeet no `sherpa-onnx`: **[não confirmado]**.
- Mitigação: a extração recebe um glossário (nomes, projetos, siglas) e corrige termos **na nota**; a transcrição fica crua, para você conferir. E o passo E2 mede com áudio seu antes de eu construir em cima.

### 5.7 Reuniões longas
2 h ≈ 40–50 mil tokens; cabe com folga no contexto de 1M, sem fatiar. Guarda: acima de ~300 mil tokens a extração recusa com mensagem clara em vez de truncar. Não construo map-reduce agora. O chat nunca carrega todas as notas: busca e lê só os blocos relevantes.

---

## 6. Fase 1 — plano e critérios de aceite

Ordem de execução. Cada entregável tem uma verificação que você consegue rodar.

### E0 — Ambiente e fumaça do SDK
- Toolchain 1.101, repositório git, workspace vazio compilando.
- **A0.1** `cargo build` passa no Linux.
- **A0.2** Script de 15 linhas no sidecar faz uma `query()` com o login do CLI e imprime a resposta, no Linux e no seu Windows. Registra tempo de subida a frio.

### E1 — Protótipo de captura (`probe`) — portão da fase
- `probe devices` · `probe record --secs 30 --out <dir>` · `probe transcribe <dir>` · `probe live`
- **A1.1 Linux**: `record` enquanto toco um áudio conhecido gera `system.wav` com RMS acima do piso e `mic.wav` válido; zero estouros de buffer reportados.
- **A1.2 Windows** (você roda e cola a saída): mesmo comando, mesmo resultado, em fone **e** em caixa de som.
- **A1.3** Com nada tocando por 10 s, `system.wav` tem a duração correta (silêncio preenchido).
- **A1.4** `transcribe` devolve segmentos com timestamp e imprime fator de tempo real e pico de RAM.
- **A1.5** `live` imprime cada segmento com o atraso entre fim da fala e texto. É a prova de que a Fase 2 reaproveita a captura.
- **Portão**: se A1.1 ou A1.2 falhar com `cpal`, troco para o plano B naquele SO e reporto antes de seguir.

### E2 — Decisão do modelo de transcrição
- **A2.1** Mesmo trecho real de 5–10 min em pt-BR com jargão, transcrito por Parakeet v3 e por Whisper (small e turbo): tabela com erros visíveis lado a lado, fator de tempo real e RAM. Você escolhe o padrão vendo o texto.

### E3 — `store`
- **A3.1** Teste: nota gerada → reanalisada → mesmos itens (ida e volta sem perda).
- **A3.2** Teste: busca por palavra sem acento acha a com acento; filtro de itens por prazo devolve só os da semana.
- **A3.3** Editar a nota à mão e reabrir o app reflete a mudança no índice.
- **A3.4** Apagar o arquivo do índice e reabrir reconstrói tudo a partir do Markdown.

### E4 — Sidecar
- **A4.1** `extract` sobre uma transcrição de teste fixa devolve JSON válido no esquema; todo item tem origem; item com origem inexistente é rejeitado (teste).
- **A4.2** `chat.send` entrega texto em streaming e a resposta final contém ao menos uma citação que resolve para um bloco real.
- **A4.3** Pergunta sem resposta nas notas devolve "não encontrei", sem inventar (teste com pergunta fora do conteúdo).
- **A4.4** Fechar o stdin encerra o sidecar e o processo `claude` em até 5 s.

### E5 — App
- **A5.1** Gravar só começa por clique. Enquanto grava: indicador na janela e na bandeja, cronômetro e nível das duas trilhas.
- **A5.2** Pausar, retomar, descartar (apaga os arquivos) e parar funcionam.
- **A5.3** Parar dispara transcrição → extração → nota salva na pasta configurada, sem outra ação sua.
- **A5.4** A nota abre no Obsidian com os links de origem funcionando.
- **A5.5** Chat responde citando a origem; clicar na citação mostra o trecho.
- **A5.6** Sem rede: grava e transcreve; extração e chat falham com mensagem clara e podem ser refeitos depois.

### E6 — Prova e medições
Gravação real de teste e um relatório `docs/MEDICOES.md` com:
- a transcrição, a nota gerada e uma pergunta respondida pelo chat com a citação;
- RAM em repouso (só bandeja) · janela aberta · gravando · transcrevendo — soma da árvore de processos, Linux e Windows;
- build limpo e incremental (Linux aqui; Windows na sua máquina), tamanho do instalador e do sidecar;
- fator de tempo real da transcrição; tempo e tokens da extração;
- chat: envio → primeiro token, com sidecar frio e aquecido (prévia do número da Fase 2).

Metas (se alguma estourar, eu reporto e proponho a correção, não escondo):

| Medida | Meta |
|---|---|
| RAM em repouso, só bandeja | ≤ 100 MB |
| RAM gravando (sem transcrever) | ≤ 250 MB |
| Pico transcrevendo | ≤ 1,6 GB |
| Build incremental do núcleo | ≤ 15 s |
| Transcrição nesta CPU | ≥ 3× tempo real |

Fora da Fase 1: atalhos globais, painel flutuante, captura de tela, transcrição durante a reunião, configuração pelo agente, MCP externo, keyring, briefing.

---

## 7. Fases seguintes (resumo)

- **Fase 2**: `stt` vira assinante do barramento; painel flutuante; atalhos; crate `screen` (`xcap` no Windows, portal no Linux); as duas ações rápidas registradas na nota.
- **Fase 3**: ferramentas `config.*` com prévia, confirmação e desfazer; campo seguro + `keyring` (aqui entra a chave de API, se for o caso); MCP externo com confirmação em toda escrita via `canUseTool`; primeiro uso guiado; briefing diário. Opção de herdar os servidores MCP que você já tem no Claude Code.
- **Fase 4**: captura periódica de tela com os controles de custo de 5.5; diarização dos "Outros" por pessoa; glossário que aprende com suas correções; nome da reunião vindo da agenda.

---

## 8. Divergências entre este plano e o código (2026-12-25)

O texto acima é o plano como foi aprovado. Estes pontos não foram implementados como escritos:

| Onde no PLANO | O que promete | O que o código faz | Situação |
|---|---|---|---|
| §4.3, linha 141 | "deixo um ajuste de offset por trilha na config" | não existe o campo | não implementado; sem medição que peça |
| §4.3, linha 143 | deduplicação com "Limiar configurável" | constante em `crates/stt/src/lib.rs` (`ECHO_SIMILARITY`) | não implementado; sem medição que peça |
| §4.4, linha 155 | `participantes: [Eu, Outros]` no frontmatter | não é gravado | não implementado |
| §4.5, linha 196 | entrada validada "contra o esquema" nos dois lados | só parcialmente: o Rust tipa as respostas; o sidecar usa `any` | parcial; os dois lados são distribuídos juntos |
| §5.4, linha 257 | ociosidade do sidecar "(5 min, configurável)" | constante de 5 min | não implementado; sem medição que peça |
| §5.5, linha 260 | reduzir a imagem "para ≤1568 px no lado maior" | a imagem vai inteira | não implementado; sem medição que peça |
| §1, linha 47 | autenticação como configuração `auth = cli \| api_key` | só existe o login do CLI | não implementado; só é preciso se o app for distribuído a outras pessoas |
