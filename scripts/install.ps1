$ErrorActionPreference = "Stop"

$Repo = "huhichao/BoltDL"
$Asset = "BoltDL-windows-x64.exe"
$DownloadUrl = "https://github.com/$Repo/releases/latest/download/$Asset"

$InstallDir = Join-Path $env:LOCALAPPDATA "BoltDL"
$ExePath = Join-Path $InstallDir "BoltDL.exe"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

# Stop running BoltDL instance if any
Get-Process -Name "BoltDL", "boltdl" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

Write-Host "Downloading BoltDL for Windows x64..." -ForegroundColor Cyan
Invoke-WebRequest -Uri $DownloadUrl -OutFile $ExePath -UseBasicParsing

# Create Start Menu & Desktop shortcuts
$WshShell = New-Object -ComObject WScript.Shell
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$Shortcuts = @(
    (Join-Path $StartMenuDir "BoltDL.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "BoltDL.lnk")
)
foreach ($LinkPath in $Shortcuts) {
    $Shortcut = $WshShell.CreateShortcut($LinkPath)
    $Shortcut.TargetPath = $ExePath
    $Shortcut.IconLocation = "$ExePath,0"
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "BoltDL - Fast Native Rust Downloader"
    $Shortcut.Save()
}

Write-Host "BoltDL installed to $ExePath!" -ForegroundColor Green
Start-Process -FilePath $ExePath
