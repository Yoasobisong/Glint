param(
    [switch]$SkipTests,
    [switch]$Online
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
Push-Location -LiteralPath $root
try {
    [string[]]$networkArgs = @('--offline')
    if ($Online) { $networkArgs = @() }
    if (-not $SkipTests) {
        Write-Host 'Checking the preview...' -ForegroundColor Cyan
        & cargo test --workspace @networkArgs
        if ($LASTEXITCODE -ne 0) { throw 'Preview tests failed; no package was published.' }
    }
    Write-Host 'Building the preview...' -ForegroundColor Cyan
    & cargo build --release -p glint-app @networkArgs
    if ($LASTEXITCODE -ne 0) { throw 'Preview build failed; no package was published.' }

    $version = [regex]::Match((Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    if (-not $version) { throw 'The workspace version is missing.' }
    $previewRoot = Join-Path $root 'artifacts\preview'
    New-Item -ItemType Directory -Path $previewRoot -Force | Out-Null
    $name = 'Glint-{0}-{1}' -f $version, (Get-Date -Format 'yyyyMMdd-HHmmss')
    $out = Join-Path $previewRoot $name
    if (Test-Path -LiteralPath $out) { $out = Join-Path $previewRoot ($name + '-' + [guid]::NewGuid().ToString('N').Substring(0,8)) }
    # Never overwrite an earlier preview or its running executable.
    New-Item -ItemType Directory -Path $out | Out-Null
    $exe = Join-Path $out 'glint.exe'
    Copy-Item -LiteralPath (Join-Path $root 'target\release\glint.exe') -Destination $exe
    Copy-Item -LiteralPath (Join-Path $root 'THIRD_PARTY_NOTICES.md') -Destination $out
    Copy-Item -LiteralPath (Join-Path $root 'LICENSES') -Destination $out -Recurse
    $docs = Join-Path $out 'docs'
    New-Item -ItemType Directory -Path $docs | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'docs\design\basic-settings-parity.md') -Destination $docs
    Copy-Item -LiteralPath (Join-Path $root 'docs\design\monitor-parity.md') -Destination $docs
    Copy-Item -LiteralPath (Join-Path $root 'docs\preview-readme.zh-CN.md') -Destination (Join-Path $out '说明.md')
    $manifest = [ordered]@{
        name = 'Glint'
        version = $version
        builtAtUtc = [DateTime]::UtcNow.ToString('o')
        variant = 'system-monitor-preview'
        testsSkipped = [bool]$SkipTests
        sha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        bytes = (Get-Item -LiteralPath $exe).Length
    }
    $manifest | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $out 'build.json') -Encoding utf8
    Write-Host ('Preview ready: ' + $exe) -ForegroundColor Green
    Write-Output $exe
}
finally {
    Pop-Location
}
