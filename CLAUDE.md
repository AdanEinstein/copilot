# Copilot de reuniões

## O que é

App desktop que grava reuniões, transcreve localmente e extrai resumo, decisões e tarefas com o Claude, salvando em Markdown.

| Pasta | O que é |
|---|---|
| `crates/{audio,stt,store}` | Captura e WAV; VAD e transcrição local; notas Markdown e índice FTS5 |
| `crates/probe` | CLI de protótipo e medição |
| `src-tauri` | App Tauri (núcleo fino) |
| `sidecar` | Agente em TypeScript (Claude Agent SDK) |
| `ui` | Interface Svelte + Vite |

## Verificar

- `scripts/check.sh` (no Windows, `scripts\check.ps1`) é o portão: `cargo test`, tipos do sidecar, testes de regras (se existirem) e check da interface.
- Ele não usa o login do Claude. Quem usa: `bun test.ts` em `sidecar/` e o autoteste `COPILOT_SELFTEST`.

## Rodar em desenvolvimento

```bash
cd sidecar && bun install && cd ../ui && bun install && cd ..
COPILOT_NOTES_DIR=$PWD/dev-vault COPILOT_CONFIG_FILE=$PWD/dev-vault/config.json ui/node_modules/.bin/tauri dev
```

## Regras da casa

- Decisões e medições ficam em `PLANO.md` e `docs/MEDICOES.md`. O que está decidido ali não se reabre sem motivo novo.
- Comentários e textos de interface em pt-BR; identificadores em inglês.
- Linhas longas de propósito: não rodar `cargo fmt` nem `prettier`.
- Código mínimo: sem abstração nem dependência nova sem necessidade. Simplificação deliberada leva comentário `// ponytail: …` dizendo o teto e o caminho de melhoria.
- Erros em Rust: `anyhow` por dentro, `String` na borda dos comandos Tauri.
- stdout do sidecar é só protocolo; diagnóstico vai para stderr.
- `sidecar/test.ts` e o autoteste do app usam o login real do Claude e gastam o limite do plano: não rodar sem necessidade.
- Rodar o app em desenvolvimento com a configuração isolada (`COPILOT_CONFIG_FILE`).
- Windows é o alvo de validação; Linux (GNOME Wayland) é o ambiente de desenvolvimento.

## Onde estão as decisões

- `PLANO.md` (registro de decisões) e `docs/MEDICOES.md` (medições; não se edita depois).
- Planos de correção em `plans/`.
