# Build the app and add it to the Windows desktop. Run again after pulling
# changes to update it:
#   powershell -ExecutionPolicy Bypass -File scripts\install-desktop.ps1
# Settings and map data stay in %APPDATA%\local.trundle.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$exe = Join-Path $env:LOCALAPPDATA 'Programs\Trundle\trundle.exe'
$running = Get-Process -Name trundle -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
if ($running) { throw 'Trundle is open. Close it, then run this again.' }

function Invoke-Step([string]$what, [scriptblock]$step) {
    Write-Host $what
    & $step
    if ($LASTEXITCODE -ne 0) { throw "$what failed." }
}

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

# The screens' packages, only when they have changed.
$have = Get-Item 'ui\node_modules\.package-lock.json' -Force -ErrorAction SilentlyContinue
if (-not $have -or $have.LastWriteTime -lt (Get-Item 'ui\package-lock.json').LastWriteTime) {
    Invoke-Step 'Installing UI packages' { npm.cmd --prefix ui ci --no-audit --no-fund }
}
Invoke-Step 'Building the screens' { npm.cmd --prefix ui run build }
# Without custom-protocol the app looks for a development server instead of
# using the screens built above. (`cargo tauri build` sets it by itself.)
Invoke-Step 'Building the app' {
    & $cargo build --release -p ride-desktop --features tauri/custom-protocol
}

New-Item -ItemType Directory -Force (Split-Path $exe) | Out-Null
Copy-Item 'target\release\ride-desktop.exe' $exe -Force

$link = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Trundle.lnk'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath = $exe
$shortcut.WorkingDirectory = Split-Path $exe
$shortcut.IconLocation = "$exe,0"
$shortcut.Description = 'Ride the roads round home on the turbo trainer'
$shortcut.Save()
Write-Host 'Installed. Look for Trundle on the desktop.'
