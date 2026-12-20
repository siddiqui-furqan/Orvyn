# Unified Orvyn V2 release build & packaging pipeline
# Usage (from Orvyn Git repo root):
#   powershell -ExecutionPolicy Bypass -File scripts\build_release_v2.ps1
param(
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$releasesDir = "..\Releases"
$v2LatestDir = "$releasesDir\V2\Latest"
$portableDir = "$v2LatestDir\Orvyn-V2-Portable"
$zipOut      = "$v2LatestDir\Orvyn-V2-Portable.zip"
$sumsOut     = "$v2LatestDir\SHA256SUMS.txt"

New-Item -ItemType Directory -Force -Path $v2LatestDir | Out-Null
New-Item -ItemType Directory -Force -Path "$releasesDir\V2\Archive" | Out-Null

if (-not $SkipTests) {
    Write-Host "[1/5] Running serial unit tests..."
    cargo test --quiet -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "Tests failed." }
}

Write-Host "[2/5] Building optimized release binary..."
cargo build --release --quiet
if ($LASTEXITCODE -ne 0) { throw "Release build failed." }

Write-Host "[3/5] Packaging portable folder (with bundled 7-Zip & licenses)..."
powershell -ExecutionPolicy Bypass -File "scripts\package_portable.ps1" -OutDir $portableDir
if ($LASTEXITCODE -ne 0) { throw "Portable packaging failed." }

Write-Host "[4/5] Creating Orvyn-V2-Portable.zip and SHA256SUMS.txt..."
if (Test-Path $zipOut) { Remove-Item -Force $zipOut }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$srcFull = (Resolve-Path $portableDir).Path
$zipFull = [System.IO.Path]::GetFullPath((Join-Path (Get-Location) $zipOut))
[System.IO.Compression.ZipFile]::CreateFromDirectory($srcFull, $zipFull, [System.IO.Compression.CompressionLevel]::Optimal, $true)
$zipMb = [math]::Round((Get-Item $zipFull).Length / 1MB, 2)
$zipHash = (Get-FileHash -Path $zipFull -Algorithm SHA256).Hash
$exeHash = (Get-FileHash -Path "$srcFull\orvyn.exe" -Algorithm SHA256).Hash
@(
    "$zipHash  Orvyn-V2-Portable.zip"
    "$exeHash  Orvyn-V2-Portable/orvyn.exe"
) | Set-Content -Path $sumsOut -Encoding UTF8
Write-Host "  Created: $zipFull ($zipMb MB)"
Write-Host "  SHA-256: $zipHash"
Write-Host "  Checksums: $sumsOut"

Write-Host "[5/5] Skipping installer build (build only after full verification)."
Write-Host "  Installer script ready at: scripts\Orvyn-Setup-V2.iss"

Write-Host "=== Release pipeline finished ==="
