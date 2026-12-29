<!-- Uma versão da logo para cada tema do GitHub: a de tinta some no fundo escuro. -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/copilot-wordmark-reversed.svg">
    <img src="docs/logo/copilot-wordmark.svg" alt="Copilot" width="260">
  </picture>
</p>

# Copilot de reuniões

**Grave a reunião, transcreva no próprio computador e receba a ata pronta: resumo, decisões, tarefas e prazos em Markdown.** App desktop gratuito e de código aberto (licença [MIT](LICENSE)) para Windows, Linux e macOS.

[Baixar a última versão](https://github.com/AdanEinstein/copilot/releases/latest) · [Página do projeto](https://adaneinstein.github.io/copilot/)

![Janela do Copilot com a nota de uma reunião: resumo, decisões e tarefas, cada item com o horário da fala](docs/img/app.jpg)

## O que ele faz

- **Grava** o microfone e o áudio do sistema ao mesmo tempo.
- **Transcreve localmente** (Parakeet, via sherpa-onnx): o áudio não sai do computador.
- **Extrai a ata com o Claude**: resumo, decisões, tarefas, prazos e dúvidas em aberto. Vai só o texto, pelo login do Claude Code que você já tem.
- **Cita a origem**: cada item leva o horário da fala, e um clique abre a transcrição naquele ponto.
- **Salva em Markdown** compatível com Obsidian, com busca em todas as reuniões e tarefas marcáveis.
- **Responde perguntas** sobre as suas reuniões e, durante a chamada, sugere respostas num painel flutuante.
- **Organiza em pastas**: crie, renomeie e arraste reuniões entre pastas na própria lista; são pastas de verdade no disco.
- **Leva o contexto para outro agente**: selecione reuniões ou pastas inteiras, clique em **Copiar contexto** e cole no Claude Code ou em outro agente que leia os arquivos do seu computador.

## Instalar

| Sistema | Arquivo | Situação |
|---|---|---|
| Windows 10 e 11 | `.exe` | plataforma validada |
| Linux | `.deb` ou `.AppImage` | ambiente de desenvolvimento (GNOME Wayland) |
| macOS 14.6+ (Apple Silicon) | `.dmg` | experimental, ainda não validado em máquina real |

Os arquivos ficam em [Releases](https://github.com/AdanEinstein/copilot/releases/latest). O app precisa do Claude Code instalado e logado (`claude`): o instalador não o embute. No macOS o app não é assinado pela Apple: na primeira vez, clique nele com o botão direito e escolha **Abrir**.

Ou instale pelo terminal, sempre a versão mais recente.

Windows (PowerShell):

```powershell
curl.exe -fLo "$env:TEMP\Copilot-setup.exe" https://github.com/AdanEinstein/copilot/releases/latest/download/Copilot-windows-x64-setup.exe; & "$env:TEMP\Copilot-setup.exe"
```

macOS (Apple Silicon, experimental):

```bash
curl -fLo /tmp/Copilot.dmg https://github.com/AdanEinstein/copilot/releases/latest/download/Copilot-macos-arm64.dmg && hdiutil attach -nobrowse -quiet /tmp/Copilot.dmg && cp -R /Volumes/Copilot/Copilot.app /Applications/ && hdiutil detach -quiet /Volumes/Copilot
```

Ubuntu e Debian:

```bash
curl -fLO https://github.com/AdanEinstein/copilot/releases/latest/download/Copilot-linux-amd64.deb && sudo apt install ./Copilot-linux-amd64.deb
```

Outras distribuições Linux:

```bash
curl -fLo ~/Copilot.AppImage https://github.com/AdanEinstein/copilot/releases/latest/download/Copilot-linux-amd64.AppImage && chmod +x ~/Copilot.AppImage && ~/Copilot.AppImage
```

### Pedir a um agente

Cole este prompt no Claude Code, no Codex, no Cursor ou em qualquer agente com acesso ao terminal:

```text
Instale o Copilot de reuniões (https://github.com/AdanEinstein/copilot) nesta máquina.

1. Descubra o sistema operacional e a arquitetura.
2. Baixe para a pasta de downloads o instalador da versão mais recente. O endereço é https://github.com/AdanEinstein/copilot/releases/latest/download/ seguido do nome do arquivo:
   - Windows x64: Copilot-windows-x64-setup.exe. Execute o instalador.
   - macOS em Apple Silicon: Copilot-macos-arm64.dmg. Monte a imagem, copie Copilot.app para /Applications e desmonte.
   - Ubuntu ou Debian amd64: Copilot-linux-amd64.deb. Instale com "sudo apt install ./Copilot-linux-amd64.deb".
   - Outro Linux amd64: Copilot-linux-amd64.AppImage. Salve em ~/Copilot.AppImage e dê permissão de execução.
   Se o sistema ou a arquitetura não estiver na lista, pare e me avise: não há instalador.
3. Mostre cada comando que pede senha ou privilégio de administrador antes de rodar. Se você não puder digitar a senha, pare e me passe o comando pronto e o caminho do arquivo baixado.
4. Confira com "claude --version" se o Claude Code está instalado e com "claude auth status" se está logado. O Copilot depende dele, instalado e logado, e o instalador não o embute. Se faltar, só me avise.
5. No fim, diga o que foi instalado, onde ficou e como abrir. No Linux com o .deb, abra pelo menu de aplicativos ou por /usr/bin/copilot: o comando "copilot" sozinho pode cair no GitHub Copilot CLI. No macOS, lembre que o app não é assinado pela Apple: na primeira vez, é botão direito no app e Abrir.
```

### Atualizações

A partir da 0.3.0, o app se atualiza sozinho: ao abrir a janela ele avisa quando há versão nova, e o botão **Atualizar agora** baixa, confere a assinatura, instala e reabre o app. No pacote `.deb` o sistema pede a senha de administrador. Nada é instalado sem você pedir.

Quem está numa versão anterior instala a 0.3.0 à mão uma vez. Da 0.2.0 à 0.2.2 o aviso existe, mas só baixa o instalador; a 0.1.0 não avisa.

## Desenvolvimento

Plano e decisões: [PLANO.md](PLANO.md). Medições da Fase 1: [docs/MEDICOES.md](docs/MEDICOES.md).

## Estrutura

| Pasta | O que é |
|---|---|
| `crates/audio` | Captura (cpal), resample para 16 kHz, barramento, WAV |
| `crates/stt` | VAD + transcrição local (sherpa-onnx, Parakeet TDT v3) |
| `crates/store` | Notas Markdown + índice SQLite FTS5 |
| `crates/probe` | CLI de protótipo e medição |
| `src-tauri` | App Tauri (núcleo fino) |
| `sidecar` | Agente em TypeScript (Claude Agent SDK) |
| `ui` | Interface Svelte + Vite |

## Pré-requisitos

- Rust 1.101 (`rustup` ou `asdf`), `bun` 1.3+, Claude Code instalado e logado (`claude`).
- Linux: `sudo apt install libwebkit2gtk-4.1-dev libpipewire-0.3-dev libasound2-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`
- Windows: "Build Tools for Visual Studio" com C++. `curl` e `tar` já vêm no Windows 10+.
- `ffmpeg` (só para importar gravações).
- Conectores externos exigem Claude Code 2.1.326 ou mais novo (`claude update`).

## Rodar

```bash
cd sidecar && bun install && cd ../ui && bun install && cd ..
COPILOT_NOTES_DIR=$PWD/dev-vault COPILOT_CONFIG_FILE=$PWD/dev-vault/config.json ui/node_modules/.bin/tauri dev
```

No PowerShell:

```powershell
cd sidecar; bun install; cd ..\ui; bun install; cd ..
$env:COPILOT_NOTES_DIR = "$PWD\dev-vault"; $env:COPILOT_CONFIG_FILE = "$PWD\dev-vault\config.json"
ui\node_modules\.bin\tauri dev
```

Com `COPILOT_NOTES_DIR` definida, o app usa configuração (`config.dev.json` ou o arquivo de `COPILOT_CONFIG_FILE`) e pasta de dados (`…/dev`) próprias, e compartilha com o app instalado só os modelos de transcrição.

Sem `COPILOT_NOTES_DIR`, as notas vão para `Documentos/Copilot` (mude em **Ajustes**). O modelo de transcrição (~640 MB) é baixado no primeiro uso.

Só a interface, no navegador, com dados de exemplo: `cd ui && bun run dev`.

## Testes

```bash
scripts/check.sh                    # verifica tudo, sem usar o login do Claude (Windows: scripts\check.ps1)
cd sidecar && bun test.ts           # extração e chat reais (usa o login real do Claude CLI)
COPILOT_SELFTEST=30 COPILOT_SELFTEST_ASK="o que foi dito?" target/debug/copilot   # app de ponta a ponta (usa o login real do Claude)
```

## Variáveis de ambiente

| Variável | O que faz |
|---|---|
| `COPILOT_NOTES_DIR` | Pasta das notas; vale no lugar da que está na configuração |
| `COPILOT_CONFIG_FILE` | Arquivo de configuração alternativo, para não mexer na configuração real |
| `COPILOT_MODELS_DIR` | Pasta dos modelos de transcrição |
| `COPILOT_CLAUDE` | Caminho do executável `claude` que o agente usa |
| `COPILOT_GLOSSARY` | Glossário separado por vírgula; vale no lugar do da configuração |
| `COPILOT_SELFTEST` | Ao abrir o app, roda o autoteste gravando essa quantidade de segundos |

## Validação no Windows (critérios A0.2 e A1.2)

No PowerShell, na pasta do projeto. Cole a saída de cada comando.

```powershell
cargo run -p probe --release -- devices
```

Toque um vídeo ou uma reunião e fale ao microfone durante a gravação. Repita com fone e com caixa de som.

```powershell
cargo run -p probe --release -- record --secs 30 --out teste
cargo run -p probe --release -- transcribe --out teste
cargo run -p probe --release -- live --secs 60
```

Silêncio do loopback: com nada tocando, a duração de `system.wav` tem que bater com `--secs`.

```powershell
cargo run -p probe --release -- record --secs 10 --out silencio
```

Agente com o login do Claude CLI:

```powershell
cd sidecar; bun install; bun smoke.ts; bun test.ts; cd ..
```

Se o link falhar no Windows, apague `.cargo/config.toml` (ele só troca o linker por `rust-lld`) e tente de novo.

Roteiro para o **app**:

1. Rode com o bloco PowerShell da seção "Rodar".
2. Grave 1 minuto com um vídeo tocando e falando ao microfone.
3. Pare e confira que a nota abre com falas de "Eu" e "Outros".
4. Durante uma gravação, teste "Sugerir resposta" no painel.
5. Confira se o painel fica fora de um compartilhamento de tela.

## Empacotar

```bash
cd sidecar && bun build --compile --minify src/main.ts --outfile ../src-tauri/binaries/copilot-agent-$(rustc --print host-tuple) && cd ..
ui/node_modules/.bin/tauri build --config src-tauri/tauri.bundle.conf.json
```

O instalador não embute o Claude Code (311 MB): o agente usa o `claude` já instalado na máquina.

## Publicar uma versão

```bash
scripts/release.sh
```

Roda `scripts/check.sh`, empacota o Linux nesta máquina, cria a release `v<versão>` (a de `src-tauri/tauri.conf.json`) e dispara o workflow `release`, que gera só o que esta máquina não consegue: o `.exe` do Windows e o `.dmg` do macOS. O workflow não roda em push nem em pull request.

Os pacotes saem assinados, para o app aceitar a atualização: a chave privada fica fora do repositório, em `~/.tauri/copilot.key` (ou no caminho de `COPILOT_SIGNING_KEY`) e no segredo `TAURI_SIGNING_PRIVATE_KEY` do GitHub. A release nasce fora do "latest"; o workflow anexa Windows e macOS, monta o `latest.json` que o app consulta (`scripts/manifest.sh`) e só então a marca como a mais recente.
