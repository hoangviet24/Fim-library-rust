param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir   = Split-Path -Parent $ScriptDir

if (-not $SkipBuild) {
    & (Join-Path $ScriptDir "build.ps1")
}

function Resolve-Iscc {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd -and (Test-Path $cmd.Source)) { return $cmd.Source }

    $candidates = @(
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    )
    foreach ($p in $candidates) {
        if ($p -and (Test-Path $p)) { return $p }
    }
    throw "Inno Setup 6 compiler (ISCC.exe) was not found."
}

$ReleaseExe = Join-Path $RootDir "target\release\FluentMediaPlayer.exe"
if (-not (Test-Path $ReleaseExe)) {
    throw "Release executable not found: $ReleaseExe. Run scripts/build.ps1 first."
}

$IsccExe   = Resolve-Iscc
$IssScript = Join-Path $RootDir "installer\installer.iss"
if (-not (Test-Path $IssScript)) {
    throw "Installer script missing: $IssScript"
}

$VlcSrc    = Join-Path $RootDir "vlc"
$AssetsSrc = Join-Path $RootDir "assets"
$DistDir   = Join-Path $RootDir "dist"
$Staging   = Join-Path $DistDir "_staging_installer"
$SetupOut  = Join-Path $DistDir "FluentMediaPlayer-Setup-x64.exe"

Write-Host "============================================================" -ForegroundColor Cyan
Write-Host "Building Windows x64 Installer (FluentMediaPlayer-Setup-x64.exe)..." -ForegroundColor Cyan
Write-Host "============================================================" -ForegroundColor Cyan

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
if (Test-Path $Staging) {
    Remove-Item -Path $Staging -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $Staging | Out-Null

# 1. Stage clean installed application files (NO portable.mode, NO local data/)
Copy-Item -Path $ReleaseExe -Destination (Join-Path $Staging "FluentMediaPlayer.exe") -Force

$DestAssets = Join-Path $Staging "assets"
New-Item -ItemType Directory -Force -Path $DestAssets | Out-Null
foreach ($assetName in @("logo.ico", "logo.png", "logo-transparent.png")) {
    $srcFile = Join-Path $AssetsSrc $assetName
    if (Test-Path $srcFile) {
        Copy-Item -Path $srcFile -Destination (Join-Path $DestAssets $assetName) -Force
    }
}

$DestVlc = Join-Path $Staging "vlc"
New-Item -ItemType Directory -Force -Path $DestVlc | Out-Null
foreach ($vlcFile in @("libvlc.dll", "libvlccore.dll", "COPYING.txt", "AUTHORS.txt", "THANKS.txt")) {
    $srcF = Join-Path $VlcSrc $vlcFile
    if (Test-Path $srcF) {
        Copy-Item -Path $srcF -Destination (Join-Path $DestVlc $vlcFile) -Force
    }
}
Copy-Item -Path (Join-Path $VlcSrc "plugins") -Destination (Join-Path $DestVlc "plugins") -Recurse -Force
# Prune unused VLC plugin categories (Qt GUI, streaming server, visualizers, Lua, DVB/discovery)
# while preserving 100% of codecs, demuxers, subtitles, outputs, chapters, and the 4 tiny DLLs
# (~230 KB total) required for 100x-speed offline OP/ED WAV audio fingerprinting.
$PrunePluginDirs = @(
    "gui", "visualization", "services_discovery", "control", "lua", "video_splitter", "keystore"
)
foreach ($pDir in $PrunePluginDirs) {
    $target = Join-Path (Join-Path $DestVlc "plugins") $pDir
    if (Test-Path $target) {
        Remove-Item -Path $target -Recurse -Force
    }
}
$KeepOnly = @{
    "stream_out"    = @("libstream_out_transcode_plugin.dll", "libstream_out_standard_plugin.dll")
    "mux"           = @("libmux_wav_plugin.dll")
    "access_output" = @("libaccess_output_file_plugin.dll")
}
foreach ($kv in $KeepOnly.GetEnumerator()) {
    $dirPath = Join-Path (Join-Path $DestVlc "plugins") $kv.Key
    if (Test-Path $dirPath) {
        Get-ChildItem -Path $dirPath -File | Where-Object { $kv.Value -notcontains $_.Name } | Remove-Item -Force
    }
}

# 2. Generate SHA-256 runtime integrity_manifest.json
$ManifestFiles = [ordered]@{}
foreach ($rel in @("FluentMediaPlayer.exe", "vlc/libvlc.dll", "vlc/libvlccore.dll", "assets/logo.ico")) {
    $full = Join-Path $Staging ($rel -replace '/', '\')
    $hash = (Get-FileHash -Path $full -Algorithm SHA256).Hash.ToLowerInvariant()
    $ManifestFiles[$rel] = $hash
}
$ManifestObj = [ordered]@{
    schema_version = 1
    generated_utc  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd HH:mm:ss 'UTC'")
    files          = $ManifestFiles
}
[System.IO.File]::WriteAllText(
    (Join-Path $Staging "integrity_manifest.json"),
    ($ManifestObj | ConvertTo-Json -Depth 4),
    [System.Text.UTF8Encoding]::new($false)
)

if (Test-Path (Join-Path $Staging "portable.mode")) {
    throw "Safety check failed: portable.mode must never exist in installer staging!"
}

# 3. Compile Windows Installer via ISCC.exe
if (Test-Path $SetupOut) {
    Remove-Item -Path $SetupOut -Force
}

& $IsccExe /Qp $IssScript
if ($LASTEXITCODE -ne 0) {
    throw "ISCC.exe failed to compile installer (exit code $LASTEXITCODE)."
}

if (-not (Test-Path $SetupOut)) {
    throw "Expected installer executable was not created at: $SetupOut"
}

$SetupSizeMB = [Math]::Round((Get-Item $SetupOut).Length / 1MB, 2)
Write-Host "SUCCESS: Created $SetupOut ($SetupSizeMB MB)" -ForegroundColor Green
