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

## Rodar

```bash
cd sidecar && bun install && cd ../ui && bun install && cd ..
COPILOT_NOTES_DIR=$PWD/dev-vault ui/node_modules/.bin/tauri dev
```

Sem `COPILOT_NOTES_DIR`, as notas vão para `Documentos/Copilot` (mude em **Ajustes**). O modelo de transcrição (~640 MB) é baixado no primeiro uso.

Só a interface, no navegador, com dados de exemplo: `cd ui && bun run dev`.

## Testes

```bash
cargo test                          # audio, stt, store
cd sidecar && bun test.ts           # extração e chat reais (usa o login do Claude CLI)
COPILOT_SELFTEST=30 COPILOT_SELFTEST_ASK="o que foi dito?" target/debug/copilot   # app de ponta a ponta
```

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

## Empacotar

```bash
cd sidecar && bun build --compile --minify src/main.ts --outfile ../src-tauri/binaries/copilot-agent-$(rustc --print host-tuple) && cd ..
ui/node_modules/.bin/tauri build --config src-tauri/tauri.bundle.conf.json
```

O instalador não embute o Claude Code (311 MB): o agente usa o `claude` já instalado na máquina.
