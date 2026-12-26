# Copilot de reuniões

Grava a reunião (microfone + áudio do sistema), transcreve localmente, extrai resumo, decisões, tarefas e prazos com o Claude, salva em Markdown compatível com Obsidian e responde perguntas citando a origem.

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
