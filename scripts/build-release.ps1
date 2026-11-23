$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    Write-Host "[1/3] Running workspace tests..." -ForegroundColor Cyan
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[2/3] Building Release binary (glint.exe)..." -ForegroundColor Cyan
    cargo build --release -p glint-app
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[3/3] Publishing to artifacts\glint.exe..." -ForegroundColor Cyan
    $outDir = Join-Path $root "artifacts"
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    $exe = Join-Path $root "target\release\glint.exe"
    $dest = Join-Path $outDir "glint.exe"
    Copy-Item $exe $dest -Force
    $sizeMb = [math]::Round((Get-Item $dest).Length / 1MB, 2)
    Write-Host "Build succeeded: $dest ($sizeMb MB)" -ForegroundColor Green
}
finally {
    Pop-Location
}
