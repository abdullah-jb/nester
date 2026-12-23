# Silent install → run → uninstall check for the installer built by package.ps1 (T7.2 "Done when").
# Installs and removes Nester on this machine: meant for CI or a throwaway PC.
#Requires -Version 7
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')

function Assert($cond, $what) { if (-not $cond) { throw "FAILED: $what" } ; Write-Host "ok: $what" }
function Invoke-Wait($file, $arguments) {
    $p = Start-Process $file -ArgumentList $arguments -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "$file exited with $($p.ExitCode)" }
}

$setup = Get-ChildItem dist/Nester-Setup-*.exe | Select-Object -First 1
Assert $setup 'installer exists'
$appDir = Join-Path $env:ProgramFiles 'Nester'
$shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Nester.lnk'

Invoke-Wait $setup.FullName '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /ALLUSERS /LOG=dist\install.log'
foreach ($f in 'Nester.exe', 'nest-cli.exe', 'nest-quick.bat', 'THIRD-PARTY-NOTICES.txt') {
    Assert (Test-Path (Join-Path $appDir $f)) "installed $f"
}
Assert (Test-Path $shortcut) 'Start menu shortcut'
foreach ($exe in 'Nester.exe', 'nest-cli.exe') {
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $appDir $exe)))
    Assert ($text -notmatch '(?i)vcruntime140') "$exe needs no Visual C++ runtime"
}
& (Join-Path $appDir 'nest-cli.exe') version
Assert ($LASTEXITCODE -eq 0) 'installed nest-cli runs'

$app = Start-Process (Join-Path $appDir 'Nester.exe') -PassThru
Start-Sleep -Seconds 10
Assert (-not $app.HasExited) 'the window program starts and stays running'
Stop-Process -Id $app.Id -Force
$app.WaitForExit()

$data = Join-Path $env:APPDATA 'Nest'
New-Item -ItemType Directory -Force -Path $data | Out-Null
Set-Content (Join-Path $data 'keep-me.txt') 'user data'

Invoke-Wait (Join-Path $appDir 'unins000.exe') '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
Assert (-not (Test-Path $appDir)) 'program folder removed'
Assert (-not (Test-Path $shortcut)) 'shortcut removed'
Assert (Test-Path (Join-Path $data 'keep-me.txt')) 'user data kept'
