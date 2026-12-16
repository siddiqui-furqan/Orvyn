param(
    [string]$Version = "1",
    [string]$OutRoot = ""
)

$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutRoot)) {
    $OutRoot = Join-Path (Split-Path -Parent $ProjectRoot) "Releases\V1"
}

Push-Location $ProjectRoot
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $ExePath = Join-Path $ProjectRoot "target\x86_64-pc-windows-gnu\release\orvyn.exe"
    if (-not (Test-Path $ExePath)) { throw "Release binary not found at $ExePath" }

    New-Item -ItemType Directory -Force -Path $OutRoot | Out-Null
    $PortableDir = Join-Path $OutRoot "Orvyn-Portable"
    if (Test-Path $PortableDir) { Remove-Item -Recurse -Force $PortableDir }

    New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $PortableDir "data") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $PortableDir "branding") | Out-Null

    Copy-Item $ExePath (Join-Path $PortableDir "orvyn.exe")
    Set-Content -Path (Join-Path $PortableDir "portable.flag") -Value "Orvyn Portable Mode" -Encoding ASCII
    Copy-Item (Join-Path $ProjectRoot "packaging\portable\README-PORTABLE.txt") (Join-Path $PortableDir "README.txt")
    Copy-Item (Join-Path $ProjectRoot "assets\branding\Orvyn-Brand-Assets\Windows\orvyn.ico") (Join-Path $PortableDir "branding\orvyn.ico")
    Copy-Item (Join-Path $ProjectRoot "assets\branding\Orvyn-Brand-Assets\BRAND-GUIDE.md") (Join-Path $PortableDir "branding\BRAND-GUIDE.md")

    $ZipPath = Join-Path $OutRoot "Orvyn-Portable-V$Version.zip"
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    Compress-Archive -Path $PortableDir -DestinationPath $ZipPath -CompressionLevel Optimal

    Write-Host "Portable build created:"
    Write-Host "  Folder: $PortableDir"
    Write-Host "  Archive: $ZipPath"
}
finally {
    Pop-Location
}
