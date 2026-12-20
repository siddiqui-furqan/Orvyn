# Builds a self-contained Orvyn V2 portable distribution folder
param(
    [string]$OutDir = "..\Releases\V2\Latest\Orvyn-V2-Portable"
)

$ErrorActionPreference = "Stop"
$exe = "target\x86_64-pc-windows-gnu\release\orvyn.exe"
if (-not (Test-Path $exe)) {
    throw "Release binary not found at $exe. Run 'cargo build --release' first."
}

if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
New-Item -ItemType Directory -Force -Path "$OutDir\licenses" | Out-Null
New-Item -ItemType Directory -Force -Path "$OutDir\data\file_tools\engines" | Out-Null

# Core single-product binary + portable mode marker
Copy-Item $exe "$OutDir\orvyn.exe"
Set-Content -Path "$OutDir\portable.flag" -Value "portable" -NoNewline

# License notices (MIT + General Sans FFL-2.0 + Manrope OFL-1.1 + Third-Party Notices)
if (Test-Path "LICENSE") { Copy-Item "LICENSE" "$OutDir\licenses\LICENSE-Orvyn-MIT.txt" }
if (Test-Path "assets\fonts\GeneralSans-FFL.txt") { Copy-Item "assets\fonts\GeneralSans-FFL.txt" "$OutDir\licenses\LICENSE-GeneralSans-FFL.txt" }
Copy-Item "assets\fonts\Manrope-OFL.txt" "$OutDir\licenses\LICENSE-Manrope-OFL.txt"
Copy-Item "THIRD-PARTY-NOTICES.md" "$OutDir\THIRD_PARTY_NOTICES.md"

# Bundle 7-Zip (separate LGPL binary) if installed locally so portable works offline out of the box
$szDir = "C:\Program Files\7-Zip"
if (Test-Path "$szDir\7z.exe") {
    $destSz = "$OutDir\data\file_tools\engines\archive-7z"
    New-Item -ItemType Directory -Force -Path $destSz | Out-Null
    Copy-Item "$szDir\7z.exe" "$destSz\7z.exe"
    if (Test-Path "$szDir\7z.dll") { Copy-Item "$szDir\7z.dll" "$destSz\7z.dll" }
    if (Test-Path "$szDir\License.txt") { Copy-Item "$szDir\License.txt" "$OutDir\licenses\LICENSE-7Zip.txt" }
    # Verify bundled 7z.exe executes cleanly
    & "$destSz\7z.exe" i | Out-Null
    Write-Host "Bundled & verified 7-Zip (7z.exe + 7z.dll, exit=$LASTEXITCODE) into portable package."
} else {
    Write-Host "7-Zip not found on build machine; portable package will detect system 7-Zip at runtime."
}

# Bundle FFmpeg if present on PATH or in vendor\ffmpeg.exe
$ff = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
if (-not $ff -and (Test-Path "vendor\ffmpeg.exe")) { $ff = "vendor\ffmpeg.exe" }
if ($ff -and (Test-Path $ff)) {
    $destFf = "$OutDir\data\file_tools\engines\media-ffmpeg"
    New-Item -ItemType Directory -Force -Path $destFf | Out-Null
    Copy-Item $ff "$destFf\ffmpeg.exe"
    & "$destFf\ffmpeg.exe" -version | Select-Object -First 1
    Write-Host "Bundled & verified FFmpeg ($ff) into portable package."
} else {
    Write-Host "FFmpeg not found on build machine; place ffmpeg.exe in data\file_tools\engines\media-ffmpeg\ when ready."
}

Write-Host "Portable package created at: $((Resolve-Path $OutDir).Path)"
Get-ChildItem -Recurse $OutDir | Select-Object FullName, Length
