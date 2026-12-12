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
        Write-Host 'Cannot find Cargo.lock next to the scripts directory.' -ForegroundColor Red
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
    # Respect CARGO_TARGET_DIR and build.target-dir in .cargo/config.toml rather
    # than assuming the default folder.
    $targetDir = $env:CARGO_TARGET_DIR
    if (-not $targetDir) {
        try {
            $metadata = cargo metadata --format-version 1 --no-deps --locked 2>$null |
                ConvertFrom-Json -ErrorAction Stop
            if ($LASTEXITCODE -eq 0 -and $metadata.target_directory) {
                $targetDir = $metadata.target_directory
            }
        } catch {
        }
    }
    if (-not $targetDir) { $targetDir = 'target' }
    cargo build --locked --release --target wasm32-unknown-unknown --lib
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $wasmPath = Join-Path $targetDir 'wasm32-unknown-unknown/release/fleece.wasm'
    if (-not (Test-Path -LiteralPath $wasmPath)) {
        Write-Host "cargo build did not produce $wasmPath." -ForegroundColor Red
        exit 1
    }
    & $bindgen.Source $wasmPath --target web --out-dir web/pkg --out-name fleece
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host 'Built web/. Serve with: python -m http.server 8080 --directory web'
} finally {
    Pop-Location
}
