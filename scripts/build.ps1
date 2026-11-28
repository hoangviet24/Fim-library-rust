$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir   = Split-Path -Parent $ScriptDir

function Resolve-Cargo {
    $cmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $fallback = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $fallback) { return $fallback }
    throw "Cargo was not found. Please install the Rust stable toolchain (https://rustup.rs)."
}

$CargoExe = Resolve-Cargo
$CargoBinDir = Split-Path -Parent $CargoExe
if ($env:PATH -notlike "*$CargoBinDir*") {
    $env:PATH = "$CargoBinDir;$env:PATH"
}

Write-Host "============================================================" -ForegroundColor Cyan
Write-Host "[1/1] Building Fluent Media Player (Rust x64 --release)..." -ForegroundColor Cyan
Write-Host "============================================================" -ForegroundColor Cyan

Push-Location $RootDir
try {
    & $CargoExe build --release --bin FluentMediaPlayer
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }

    $ExePath = Join-Path $RootDir "target\release\FluentMediaPlayer.exe"
    if (-not (Test-Path $ExePath)) {
        throw "Expected release binary was not produced at: $ExePath"
    }

    $SizeMB = [Math]::Round((Get-Item $ExePath).Length / 1MB, 2)
    Write-Host "SUCCESS: Built $ExePath ($SizeMB MB)" -ForegroundColor Green
}
finally {
    Pop-Location
}
