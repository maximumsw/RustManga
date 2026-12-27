# Makes the installer out of the folder RustManga-windows and tries it: it has
# to install, to replace a running program, and to go away again.
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { choco install innosetup -y --no-progress }
& $iscc /Qp "/DVersion=$Version" "$PSScriptRoot\setup.iss"
if ($LASTEXITCODE) { throw 'The installer was not made' }

$setup = (Resolve-Path "$PSScriptRoot\..\dist\RustManga-$Version-windows-x64-setup.exe").Path
$dir = "$env:LOCALAPPDATA\Programs\RustManga"
$exe = "$dir\rustmanga.exe"
$links = "$([Environment]::GetFolderPath('Desktop'))\RustManga.lnk", "$([Environment]::GetFolderPath('Programs'))\RustManga.lnk"
function Check($what, $ok) { if (-not $ok) { throw "Failed: $what" }; Write-Host "Good: $what" }
function Running { @(Get-Process rustmanga -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) }
function Setup { $p = Start-Process $setup $args -PassThru; $null = $p.Handle; if (-not $p.WaitForExit(120000)) { throw 'The installer hangs' }; $p.ExitCode }

Check 'installs' ((Setup /VERYSILENT /SUPPRESSMSGBOXES /NORESTART) -eq 0)
Check 'the program and its remover are there' ((Test-Path $exe) -and (Test-Path "$dir\unins000.exe"))
Check 'the shortcuts are there' (-not ($links | Where-Object { -not (Test-Path $_) }))
Check 'it is among the installed apps' (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'RustManga' })
Check 'nothing starts unasked' ((Running).Count -eq 0)
Start-Process $exe
Start-Sleep 8
$old = Running
Check 'the program runs' ($old.Count -eq 1)
# As an update from within the app does.
Check 'updates a running program' ((Setup /SILENT /SUPPRESSMSGBOXES /NORESTART /relaunch=1) -eq 0)
Start-Sleep 8
$new = Running
Check 'the new one has taken its place' ($new.Count -eq 1 -and $new[0].Id -ne $old[0].Id)
$new | Stop-Process -Force
Start-Sleep 2
Start-Process "$dir\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait
Start-Sleep 5
Check 'nothing is left' (-not ((@($exe) + $links) | Where-Object { Test-Path $_ }))
