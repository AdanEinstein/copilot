#!/usr/bin/env bash
# Monta o latest.json que o atualizador do app consulta, a partir das assinaturas (.sig) de uma release.
# Uso: scripts/manifest.sh v0.3.0 <pasta com os .sig> > latest.json
# Entra só a plataforma cujo .sig existe: se o macOS falhar no workflow, as outras se atualizam do mesmo jeito.
set -euo pipefail
tag=$1
sigs=$2
base="https://github.com/AdanEinstein/copilot/releases/download/$tag"

# $1: a chave que o plugin procura (`so-arquitetura-instalador`, depois `so-arquitetura`). $2: o arquivo da release.
entry() {
  [ -f "$sigs/$2.sig" ] || return 0
  jq -n --arg key "$1" --arg url "$base/$2" --rawfile sig "$sigs/$2.sig" '{($key): {url: $url, signature: ($sig | rtrimstr("\n"))}}'
}

# No Linux há dois pacotes, e cada um só se troca pelo próprio tipo; Windows e macOS têm um só.
{
  entry linux-x86_64-appimage Copilot-linux-amd64.AppImage
  entry linux-x86_64-deb Copilot-linux-amd64.deb
  entry windows-x86_64 Copilot-windows-x64-setup.exe
  entry darwin-aarch64 Copilot-macos-arm64.app.tar.gz
} | jq -s -e --arg version "${tag#v}" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  '{version: $version, pub_date: $date, platforms: (add // {})} | if (.platforms | length) == 0 then error("nenhuma assinatura encontrada") else . end'
