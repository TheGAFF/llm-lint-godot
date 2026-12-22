#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$env:CI_PWSH = (Get-Process -Id $PID).Path
Push-Location $PSScriptRoot
try {
    & python3.13.exe -B .ci/runner.py @args
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}
