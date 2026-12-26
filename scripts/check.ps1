# Portao unico de verificacao (mesmas etapas do check.sh). Nao chama o Claude nem precisa de login.
# Sem acentos de proposito: o Windows PowerShell 5.1 le UTF-8 sem BOM errado.
$ErrorActionPreference = "Stop"

function Assert-Ok {
    if ($LASTEXITCODE -ne 0) { throw "falhou com codigo $LASTEXITCODE" }
}

Push-Location "$PSScriptRoot\.."
try {
    Write-Host "== Rust: cargo test"
    cargo test --workspace
    Assert-Ok

    Write-Host "== sidecar: tipos"
    Push-Location sidecar
    try {
        bun install --frozen-lockfile
        Assert-Ok
        node_modules\.bin\tsc --noEmit -p .
        Assert-Ok

        if (Test-Path rules.test.ts) {
            Write-Host "== sidecar: testes de regras"
            bun test rules.test.ts
            Assert-Ok
        }
    } finally { Pop-Location }

    Write-Host "== ui: check"
    Push-Location ui
    try {
        bun install --frozen-lockfile
        Assert-Ok
        bun run check
        Assert-Ok
    } finally { Pop-Location }

    Write-Host "ok"
} finally { Pop-Location }
