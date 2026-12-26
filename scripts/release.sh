#!/usr/bin/env bash
# Publica uma versão: confere, empacota o Linux aqui, cria a release e pede ao GitHub os instaladores de Windows e macOS.
# Testes e Linux ficam nesta máquina de propósito: o workflow só gasta minutos com o que ela não consegue gerar.
# A versão é a de src-tauri/tauri.conf.json (mude lá e no Cargo.toml antes de publicar).
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json)
[ -n "$version" ] || { echo "versão não encontrada em src-tauri/tauri.conf.json" >&2; exit 1; }
grep -q "\"softwareVersion\": \"$version\"" docs/index.html || { echo "docs/index.html ainda não está na versão $version" >&2; exit 1; }
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "há mudanças sem commit" >&2; exit 1; }
git fetch --quiet origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "HEAD não é o origin/main: faça push antes" >&2; exit 1; }

scripts/check.sh

(cd sidecar && bun build --compile --minify src/main.ts --outfile "../src-tauri/binaries/copilot-agent-$(rustc --print host-tuple)")
ui/node_modules/.bin/tauri build --config src-tauri/tauri.bundle.conf.json --bundles appimage
# O atalho com o caminho inteiro (src-tauri/copilot.desktop) entra só no .deb: o AppImage reaproveita o modelo do .deb
# e o lançador dele executa o Exec ao pé da letra, onde /usr/bin/copilot não existe. `tauri bundle` não recompila.
ui/node_modules/.bin/tauri bundle --config src-tauri/tauri.bundle.conf.json --config '{"bundle":{"linux":{"deb":{"desktopTemplate":"copilot.desktop"}}}}' --bundles deb

# Nomes sem a versão: a página e o README apontam para releases/latest/download/<nome>.
out=target/release/bundle
cp "$out"/deb/Copilot_"$version"_*.deb "$out"/Copilot-linux-amd64.deb
cp "$out"/appimage/Copilot_"$version"_*.AppImage "$out"/Copilot-linux-amd64.AppImage
gh release create "v$version" --target "$(git rev-parse HEAD)" --title "Copilot $version" --generate-notes \
  "$out"/Copilot-linux-amd64.deb "$out"/Copilot-linux-amd64.AppImage
gh workflow run release.yml -f tag="v$version"
echo "Release v$version criada com o Linux. Windows e macOS estão sendo gerados: gh run watch"
