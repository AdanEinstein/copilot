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
# O app só instala atualização assinada pela chave cuja metade pública está em tauri.conf.json.
# A privada fica fora do repositório, sem senha; o workflow usa a mesma, no segredo TAURI_SIGNING_PRIVATE_KEY.
key="${COPILOT_SIGNING_KEY:-$HOME/.tauri/copilot.key}"
[ -f "$key" ] || { echo "chave de assinatura não encontrada em $key" >&2; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""

scripts/check.sh

(cd sidecar && bun build --compile --minify src/main.ts --outfile "../src-tauri/binaries/copilot-agent-$(rustc --print host-tuple)")
ui/node_modules/.bin/tauri build --config src-tauri/tauri.bundle.conf.json --bundles appimage
# O atalho com o caminho inteiro (src-tauri/copilot.desktop) entra só no .deb: o AppImage reaproveita o modelo do .deb
# e o lançador dele executa o Exec ao pé da letra, onde /usr/bin/copilot não existe. `tauri bundle` não recompila.
ui/node_modules/.bin/tauri bundle --config src-tauri/tauri.bundle.conf.json --config '{"bundle":{"linux":{"deb":{"desktopTemplate":"copilot.desktop"}}}}' --bundles deb

# Nomes sem a versão: a página e o README apontam para releases/latest/download/<nome>.
out=target/release/bundle
# Os .sig são as assinaturas que o atualizador confere; o workflow junta todas no latest.json.
for kind in deb AppImage; do
  dir=$(echo "$kind" | tr '[:upper:]' '[:lower:]')
  cp "$out/$dir"/Copilot_"$version"_*."$kind" "$out/Copilot-linux-amd64.$kind"
  cp "$out/$dir"/Copilot_"$version"_*."$kind".sig "$out/Copilot-linux-amd64.$kind.sig"
done
# Fora do "latest" por enquanto: quem marca é o workflow, depois de anexar Windows, macOS e o latest.json.
# Assim os links da página e o aviso do app nunca apontam para uma release pela metade.
gh release create "v$version" --target "$(git rev-parse HEAD)" --title "Copilot $version" --generate-notes --latest=false \
  "$out"/Copilot-linux-amd64.deb "$out"/Copilot-linux-amd64.deb.sig "$out"/Copilot-linux-amd64.AppImage "$out"/Copilot-linux-amd64.AppImage.sig
gh workflow run release.yml -f tag="v$version"
echo "Release v$version criada com o Linux. Windows, macOS e o latest.json estão sendo gerados: gh run watch"
