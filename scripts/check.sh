#!/usr/bin/env bash
# Portão único de verificação. Não chama o Claude nem precisa de login.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== Rust: cargo test"
cargo test --workspace

# Um comando por linha: com `&&`, o set -e ignoraria a falha dos que não são o último.
echo "== sidecar: tipos"
(
  cd sidecar
  bun install --frozen-lockfile
  node_modules/.bin/tsc --noEmit -p .
)

if [ -f sidecar/rules.test.ts ]; then
  echo "== sidecar: testes de regras"
  (
    cd sidecar
    bun test rules.test.ts
  )
fi

echo "== ui: check"
(
  cd ui
  bun install --frozen-lockfile
  bun run check
)

echo ok
