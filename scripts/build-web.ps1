#!/usr/bin/env pwsh
# Build the browser cdylib and generate its ES-module bindings.
# Windows counterpart of build-web.sh. Works in Windows PowerShell 5.1 and
# PowerShell 7; native commands write progress to stderr, so this script checks
# exit codes explicitly instead of treating every error record as terminating.
$ErrorActionPreference = 'Continue'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $lockPath = Join-Path (Get-Location) 'Cargo.lock'
    if (-not (Test-Path -LiteralPath $lockPath)) {
        Write-Host 'Cannot find Cargo.lock; run this script from the repository.' -ForegroundColor Red
        exit 1
    }
    $lock = Get-Content -Raw -LiteralPath $lockPath
    if ($lock -notmatch '(?m)^name = "wasm-bindgen"\r?\nversion = "([^"]+)"') {
        Write-Host 'Cannot find the wasm-bindgen version in Cargo.lock.' -ForegroundColor Red
        exit 1
    }
    $bindgenVersion = $Matches[1]
    $bindgen = Get-Command wasm-bindgen -ErrorAction SilentlyContinue
    if (-not $bindgen) {
        Write-Host "Install the matching binding generator: cargo install wasm-bindgen-cli --version $bindgenVersion --locked" -ForegroundColor Red
        exit 1
    }
    $installed = (& $bindgen.Source --version) -join ''
    if ($LASTEXITCODE -ne 0) {
        Write-Host 'wasm-bindgen could not be run.' -ForegroundColor Red
        exit 1
    }
    if ($installed -ne "wasm-bindgen $bindgenVersion") {
        Write-Host "wasm-bindgen-cli must match Cargo.lock ($bindgenVersion); found '$installed'." -ForegroundColor Red
        exit 1
    }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    cargo build --locked --release --target wasm32-unknown-unknown --lib
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $bindgen.Source (Join-Path $targetDir 'wasm32-unknown-unknown/release/fleece.wasm') `
        --target web --out-dir web/pkg --out-name fleece
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host 'Built web/. Serve with: python -m http.server 8080 --directory web'
} finally {
    Pop-Location
}
