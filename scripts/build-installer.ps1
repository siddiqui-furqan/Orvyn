$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
$IssPath = Join-Path $ProjectRoot "packaging\installer\Orvyn.iss"

Push-Location $ProjectRoot
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $IsccCandidates = @(
        @(
            (Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
            (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
            "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
            "C:\Program Files\Inno Setup 6\ISCC.exe"
        ) | Where-Object { $_ -and (Test-Path $_) }
    )

    if ($IsccCandidates.Count -eq 0) {
        throw "Inno Setup 6 (ISCC.exe) is not installed on this machine. Install JRSoftware.InnoSetup and re-run."
    }

    $Iscc = $IsccCandidates[0]
    & $Iscc $IssPath
    if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed with code $LASTEXITCODE" }
    Write-Host "Installer built via $Iscc"
}
finally {
    Pop-Location
}
