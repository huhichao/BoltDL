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

# Register boltdl:// custom URL protocol (HKCU, no admin required) for browser extension wake-up
$ProtoBase = "HKCU:\Software\Classes\boltdl"
New-Item -Path "$ProtoBase\shell\open\command" -Force | Out-Null
Set-ItemProperty -Path $ProtoBase -Name "(default)" -Value "URL:BoltDL Protocol"
Set-ItemProperty -Path $ProtoBase -Name "URL Protocol" -Value ""
Set-ItemProperty -Path "$ProtoBase\shell\open\command" -Name "(default)" -Value "`"$ExePath`" `"%1`""

Write-Host "BoltDL installed to $ExePath!" -ForegroundColor Green
Start-Process -FilePath $ExePath
