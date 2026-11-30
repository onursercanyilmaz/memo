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
Copy-Item -Path $ExeSource -Destination $InstalledExe -Force

$WshShell = New-Object -ComObject WScript.Shell

# Create Desktop Shortcut
$DesktopPath = [Environment]::GetFolderPath("Desktop")
$DesktopShortcut = $WshShell.CreateShortcut((Join-Path $DesktopPath "Memo.lnk"))
$DesktopShortcut.TargetPath = $InstalledExe
$DesktopShortcut.WorkingDirectory = $InstallDir
$DesktopShortcut.IconLocation = "$InstalledExe,0"
$DesktopShortcut.Description = "Memo - Ultra-Lightweight Rust Clipboard Manager"
$DesktopShortcut.Save()

# Create Start Menu Shortcut
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$StartShortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "Memo.lnk"))
$StartShortcut.TargetPath = $InstalledExe
$StartShortcut.WorkingDirectory = $InstallDir
$StartShortcut.IconLocation = "$InstalledExe,0"
$StartShortcut.Description = "Memo - Ultra-Lightweight Rust Clipboard Manager"
$StartShortcut.Save()

if ($Autostart) {
    Set-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "MemoClipboard" -Value "`"$InstalledExe`""
}

Write-Host "Memo installed to $InstallDir" -ForegroundColor Green
Write-Host "Desktop shortcut created: $(Join-Path $DesktopPath 'Memo.lnk')" -ForegroundColor Green
