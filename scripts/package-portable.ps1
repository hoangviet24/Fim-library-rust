param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir   = Split-Path -Parent $ScriptDir

if (-not $SkipBuild) {
    & (Join-Path $ScriptDir "build.ps1")
}

$ReleaseExe = Join-Path $RootDir "target\release\FluentMediaPlayer.exe"
if (-not (Test-Path $ReleaseExe)) {
    throw "Release executable not found: $ReleaseExe. Run scripts/build.ps1 first."
}

$VlcSrc    = Join-Path $RootDir "vlc"
$AssetsSrc = Join-Path $RootDir "assets"
if (-not (Test-Path (Join-Path $VlcSrc "libvlc.dll"))) {
    throw "Required runtime dependency missing: vlc\libvlc.dll"
}
if (-not (Test-Path (Join-Path $VlcSrc "libvlccore.dll"))) {
    throw "Required runtime dependency missing: vlc\libvlccore.dll"
}
if (-not (Test-Path (Join-Path $VlcSrc "plugins"))) {
    throw "Required runtime directory missing: vlc\plugins"
}
if (-not (Test-Path (Join-Path $AssetsSrc "logo.ico"))) {
    throw "Required icon asset missing: assets\logo.ico"
}

$DistDir        = Join-Path $RootDir "dist"
$StagingParent  = Join-Path $DistDir "_staging_portable"
$PortableFolder = Join-Path $StagingParent "FluentMediaPlayer-Portable"
$ZipOutput      = Join-Path $DistDir "FluentMediaPlayer-Portable-x64.zip"

Write-Host "============================================================" -ForegroundColor Cyan
Write-Host "Preparing Portable x64 Package..." -ForegroundColor Cyan
Write-Host "============================================================" -ForegroundColor Cyan

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
if (Test-Path $StagingParent) {
    Remove-Item -Path $StagingParent -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $PortableFolder | Out-Null

# 1. Copy executable
Copy-Item -Path $ReleaseExe -Destination (Join-Path $PortableFolder "FluentMediaPlayer.exe") -Force

# 2. Create portable.mode marker
Set-Content -Path (Join-Path $PortableFolder "portable.mode") -Value "Portable Mode Enabled - Application data is stored in ./data" -Encoding UTF8

# 3. Copy assets/
$DestAssets = Join-Path $PortableFolder "assets"
New-Item -ItemType Directory -Force -Path $DestAssets | Out-Null
foreach ($assetName in @("logo.ico", "logo.png", "logo-transparent.png")) {
    $srcFile = Join-Path $AssetsSrc $assetName
    if (Test-Path $srcFile) {
        Copy-Item -Path $srcFile -Destination (Join-Path $DestAssets $assetName) -Force
    }
}

# 4. Copy vlc/ runtime (libvlc.dll, libvlccore.dll, plugins/, and license notices)
$DestVlc = Join-Path $PortableFolder "vlc"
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

# 5. Generate SHA-256 runtime integrity_manifest.json
$ManifestFiles = [ordered]@{}
foreach ($rel in @("FluentMediaPlayer.exe", "vlc/libvlc.dll", "vlc/libvlccore.dll", "assets/logo.ico")) {
    $full = Join-Path $PortableFolder ($rel -replace '/', '\')
    $hash = (Get-FileHash -Path $full -Algorithm SHA256).Hash.ToLowerInvariant()
    $ManifestFiles[$rel] = $hash
}
$ManifestObj = [ordered]@{
    schema_version = 1
    generated_utc  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd HH:mm:ss 'UTC'")
    files          = $ManifestFiles
}
$ManifestJson = $ManifestObj | ConvertTo-Json -Depth 4
[System.IO.File]::WriteAllText((Join-Path $PortableFolder "integrity_manifest.json"), $ManifestJson, [System.Text.UTF8Encoding]::new($false))

# 6. Run self-verification on the staged Portable binary (initializes clean data/{library.db, thumb_cache/, backups/})
$StagedExe = Join-Path $PortableFolder "FluentMediaPlayer.exe"
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $StagedExe
$psi.Arguments = "--verify-self"
$psi.WorkingDirectory = $PortableFolder
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.UseShellExecute = $false
$proc = [System.Diagnostics.Process]::Start($psi)
$stdout = $proc.StandardOutput.ReadToEnd()
$stderr = $proc.StandardError.ReadToEnd()
$proc.WaitForExit()
if ($proc.ExitCode -ne 0) {
    throw "Portable self-verification failed (exit $($proc.ExitCode)): $stdout $stderr"
}
Write-Host "  Verified Portable Runtime: $($stdout.Trim())" -ForegroundColor Gray

# Ensure WAL temporary sidecars are checkpointed/absent and required directories exist
foreach ($sub in @("data", "data\thumb_cache", "data\backups")) {
    New-Item -ItemType Directory -Force -Path (Join-Path $PortableFolder $sub) | Out-Null
}
if (-not (Test-Path (Join-Path $PortableFolder "data\library.db"))) {
    throw "Expected initialized SQLite database at FluentMediaPlayer-Portable\data\library.db"
}

# 7. Create ZIP archive preserving empty directories (thumb_cache/, backups/) under FluentMediaPlayer-Portable/
if (Test-Path $ZipOutput) {
    Remove-Item -Path $ZipOutput -Force
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$zipStream = [System.IO.File]::Open($ZipOutput, [System.IO.FileMode]::Create)
try {
    $archive = New-Object System.IO.Compression.ZipArchive($zipStream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
    try {
        $baseLen = $StagingParent.TrimEnd('\').Length + 1
        foreach ($dir in (Get-ChildItem -Path $PortableFolder -Recurse -Directory)) {
            if ((Get-ChildItem -Path $dir.FullName -Force | Measure-Object).Count -eq 0) {
                $relDir = ($dir.FullName.Substring($baseLen) -replace '\\', '/') + '/'
                [void]$archive.CreateEntry($relDir)
            }
        }
        foreach ($file in (Get-ChildItem -Path $PortableFolder -Recurse -File)) {
            $relFile = $file.FullName.Substring($baseLen) -replace '\\', '/'
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive,
                $file.FullName,
                $relFile,
                [System.IO.Compression.CompressionLevel]::Optimal
            ) | Out-Null
        }
    }
    finally {
        $archive.Dispose()
    }
}
finally {
    $zipStream.Dispose()
}

if (-not (Test-Path $ZipOutput)) {
    throw "Failed to generate Portable ZIP archive at: $ZipOutput"
}

$ZipSizeMB = [Math]::Round((Get-Item $ZipOutput).Length / 1MB, 2)
Write-Host "SUCCESS: Created $ZipOutput ($ZipSizeMB MB)" -ForegroundColor Green
