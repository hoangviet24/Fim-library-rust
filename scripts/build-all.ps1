$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir   = Split-Path -Parent $ScriptDir
$StartTime = Get-Date

Write-Host "========================================================================" -ForegroundColor Cyan
Write-Host " FLUENT MEDIA PLAYER (RUST x64) - FULL RELEASE BUILD & PACKAGING" -ForegroundColor Cyan
Write-Host "========================================================================" -ForegroundColor Cyan

# Clean any legacy PyInstaller folder in dist/ so dist/ holds only clean x64 Rust packages
$LegacyPyDist = Join-Path $RootDir "dist\FluentMediaPlayer"
if (Test-Path $LegacyPyDist) {
    Remove-Item -Path $LegacyPyDist -Recurse -Force
}

# 1. Compile Rust Release Binary
& (Join-Path $ScriptDir "build.ps1")

# 2. Package Portable ZIP (`dist/FluentMediaPlayer-Portable-x64.zip`)
& (Join-Path $ScriptDir "package-portable.ps1") -SkipBuild

# 3. Package Windows Installer (`dist/FluentMediaPlayer-Setup-x64.exe`)
& (Join-Path $ScriptDir "package-installer.ps1") -SkipBuild

# 4. Clean temporary staging folders while keeping verified outputs in dist/
foreach ($tempDir in @(
    (Join-Path $RootDir "dist\_staging_portable"),
    (Join-Path $RootDir "dist\_staging_installer")
)) {
    if (Test-Path $tempDir) {
        Remove-Item -Path $tempDir -Recurse -Force
    }
}

# 5. Final Verification & Checksums
$PortableZip = Join-Path $RootDir "dist\FluentMediaPlayer-Portable-x64.zip"
$SetupExe    = Join-Path $RootDir "dist\FluentMediaPlayer-Setup-x64.exe"

foreach ($artifact in @($PortableZip, $SetupExe)) {
    if (-not (Test-Path $artifact)) {
        throw "CRITICAL: Required release deliverable missing: $artifact"
    }
    if ((Get-Item $artifact).Length -lt 1MB) {
        throw "CRITICAL: Deliverable size looks abnormally small: $artifact"
    }
}

$ZipHash   = (Get-FileHash -Path $PortableZip -Algorithm SHA256).Hash.ToLowerInvariant()
$SetupHash = (Get-FileHash -Path $SetupExe -Algorithm SHA256).Hash.ToLowerInvariant()
$ZipSize   = (Get-Item $PortableZip).Length
$SetupSize = (Get-Item $SetupExe).Length
$Elapsed   = [Math]::Round(((Get-Date) - $StartTime).TotalSeconds, 1)

Write-Host ""
Write-Host "========================================================================" -ForegroundColor Green
Write-Host " ALL RELEASE DELIVERABLES BUILT & VERIFIED IN ${Elapsed}s" -ForegroundColor Green
Write-Host "========================================================================" -ForegroundColor Green
Write-Host ("1. Portable ZIP : {0} ({1:N0} bytes)" -f $PortableZip, $ZipSize)
Write-Host ("   SHA-256      : {0}" -f $ZipHash)
Write-Host ("2. Installer EXE: {0} ({1:N0} bytes)" -f $SetupExe, $SetupSize)
Write-Host ("   SHA-256      : {0}" -f $SetupHash)
Write-Host "========================================================================" -ForegroundColor Green
