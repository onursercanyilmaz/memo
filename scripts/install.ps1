param(
    [switch]$Autostart
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$ExeSource = Join-Path $RepoRoot "target\release\memo.exe"

if (-not (Test-Path $ExeSource)) {
    Write-Host "Building memo.exe (release)..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    cargo build --release
    Pop-Location
}

$InstallDir = Join-Path $env:LOCALAPPDATA "Memo"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

# Stop running instance if present
Stop-Process -Name memo -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

$InstalledExe = Join-Path $InstallDir "memo.exe"
$InstalledIco = Join-Path $InstallDir "memo.ico"
Copy-Item -Path $ExeSource -Destination $InstalledExe -Force
Copy-Item -Path (Join-Path $RepoRoot "assets\memo.ico") -Destination $InstalledIco -Force

$WshShell = New-Object -ComObject WScript.Shell

# Create Desktop Shortcut
$DesktopPath = [Environment]::GetFolderPath("Desktop")
$DesktopShortcut = $WshShell.CreateShortcut((Join-Path $DesktopPath "Memo.lnk"))
$DesktopShortcut.TargetPath = $InstalledExe
$DesktopShortcut.WorkingDirectory = $InstallDir
$DesktopShortcut.IconLocation = "$InstalledIco,0"
$DesktopShortcut.Description = "Memo - Ultra-Lightweight Rust Clipboard Manager"
$DesktopShortcut.Save()

# Create Start Menu Shortcut
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$StartShortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "Memo.lnk"))
$StartShortcut.TargetPath = $InstalledExe
$StartShortcut.WorkingDirectory = $InstallDir
$StartShortcut.IconLocation = "$InstalledIco,0"
$StartShortcut.Description = "Memo - Ultra-Lightweight Rust Clipboard Manager"
$StartShortcut.Save()

# Refresh Windows icon cache so Taskbar & Desktop show the icon immediately
try { ie4uinit.exe -show } catch {}

if ($Autostart) {
    Set-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "MemoClipboard" -Value "`"$InstalledExe`""
}

Write-Host "Memo installed to $InstallDir" -ForegroundColor Green
Write-Host "Desktop shortcut created: $(Join-Path $DesktopPath 'Memo.lnk')" -ForegroundColor Green
