<#
.SYNOPSIS
    Build BoltDL Chrome extension, Release binaries, and Windows Inno Setup installer.
.EXAMPLE
    .\scripts\package-windows-installer.ps1
    .\scripts\package-windows-installer.ps1 -SkipBuild -SkipExtension
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [switch]$SkipExtension,
    [switch]$SkipBuild,
    [string]$Target = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $RepoRoot

try {
    if (-not $Version) {
        $cargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
        if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
            $Version = $Matches[1]
        } else {
            $Version = "0.2.2"
        }
    }

    # 1. Locate Inno Setup 6 compiler (ISCC.exe)
    $isccCmd = Get-Command iscc -ErrorAction SilentlyContinue
    $iscc = if ($isccCmd) { $isccCmd.Source } else { $null }
    if (-not $iscc) {
        $candidates = @(
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
            "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
            "C:\Program Files\Inno Setup 6\ISCC.exe"
        )
        $iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    }
    if (-not $iscc) {
        throw "Inno Setup 6 (ISCC.exe) not found. Install it with: winget install --id JRSoftware.InnoSetup -e --scope user"
    }

    # 2. Build Chrome extension so crates/desktop/build.rs embeds it
    if (-not $SkipExtension) {
        Write-Host "==> Building browser extension..." -ForegroundColor Cyan
        Push-Location (Join-Path $RepoRoot "extension")
        try {
            if (-not (Test-Path "node_modules")) {
                npm ci
                if ($LASTEXITCODE -ne 0) { throw "npm ci failed" }
            }
            npm run build
            if ($LASTEXITCODE -ne 0) { throw "npm run build failed" }
        } finally {
            Pop-Location
        }
    }

    # 3. Build Release binaries
    if (-not $SkipBuild) {
        Write-Host "==> Building Rust release binaries..." -ForegroundColor Cyan
        $cargoArgs = @("build", "--release", "-p", "boltdl-desktop", "-p", "boltdl-cli")
        if ($Target) {
            $cargoArgs += @("--target", $Target)
        }
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    }

    $binRelDir = if ($Target) { "..\..\target\$Target\release" } else { "..\..\target\release" }
    $binAbsDir = if ($Target) { Join-Path $RepoRoot "target\$Target\release" } else { Join-Path $RepoRoot "target\release" }
    $exePath = Join-Path $binAbsDir "boltdl.exe"
    if (-not (Test-Path $exePath)) {
        throw "Expected binary not found: $exePath"
    }

    New-Item -ItemType Directory -Force -Path (Join-Path $RepoRoot "dist") | Out-Null

    # 4. Compile Inno Setup installer
    Write-Host "==> Packaging Windows installer (v$Version)..." -ForegroundColor Cyan
    & $iscc "/DAppVersion=$Version" "/DBinDir=$binRelDir" (Join-Path $RepoRoot "scripts\installer\BoltDL.iss")
    if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed" }

    $setupExe = Join-Path $RepoRoot "dist\BoltDL-windows-x64-setup.exe"
    $sizeMB = [Math]::Round((Get-Item $setupExe).Length / 1MB, 2)
    Write-Host ""
    Write-Host "Done! Installer generated:" -ForegroundColor Green
    Write-Host "  $setupExe ($sizeMB MB)" -ForegroundColor Green
} finally {
    Pop-Location
}
