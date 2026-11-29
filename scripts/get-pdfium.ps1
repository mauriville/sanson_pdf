param([string]$Build = "8125")
$ErrorActionPreference = "Stop"

if (-not $Build) {
    throw "Pass the PDFium build expected by pdfium-render (currently 8125)."
}

$base = "https://github.com/bblanchon/pdfium-binaries/releases"
$url = "$base/download/chromium%2F$Build/pdfium-win-x64.tgz"
$dest = "vendor\pdfium\win-x64"
New-Item -ItemType Directory -Force $dest | Out-Null
Invoke-WebRequest $url -OutFile "$dest\pdfium.tgz"
tar -xzf "$dest\pdfium.tgz" -C $dest

if (-not (Test-Path "$dest\bin\pdfium.dll")) {
    throw "Expected PDFium DLL was not found at $dest\bin\pdfium.dll"
}

Write-Host "PDFium $Build installed at $dest\bin\pdfium.dll"
