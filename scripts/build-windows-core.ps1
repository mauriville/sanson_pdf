param([switch]$WithCli)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$generator = Get-Command uniffi-bindgen-cs -ErrorAction SilentlyContinue
$requiredVersion = "0.12.1+v0.32.2"
if (!$generator -or (& $generator.Source --version) -notlike "* $requiredVersion") {
    throw "Install uniffi-bindgen-cs v0.12.1+v0.32.2 (see README.md)."
}
$pdfium = Join-Path $root "vendor/pdfium/win-x64/bin/pdfium.dll"
if (!(Test-Path $pdfium)) {
    throw "PDFium is missing; run scripts/get-pdfium.ps1 first."
}

Push-Location $root
try {
    $packages = @("-p", "sanson-ffi", "--lib")
    if ($WithCli) { $packages = @("-p", "sanson-ffi", "-p", "sanson-cli") }
    cargo build --locked @packages --release --target x86_64-pc-windows-msvc --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "Windows Rust build failed." }

    $library = Join-Path $root "target/x86_64-pc-windows-msvc/release/sanson_ffi.dll"
    $output = Join-Path $root "windows/SansonCore/Generated"
    $config = Join-Path $root "windows/SansonCore/uniffi.toml"
    $bindgenWorkspace = Join-Path $root "target/windows-bindgen"
    New-Item -ItemType Directory -Force $output | Out-Null
    New-Item -ItemType Directory -Force $bindgenWorkspace | Out-Null
    # The generator calls cargo metadata even though our proc-macro API and config
    # come from the DLL and TOML. Give it a standalone workspace with no dependencies.
    @'
[package]
name = "sanson-windows-bindgen"
version = "0.0.0"
edition = "2024"

[lib]
path = "lib.rs"

[workspace]
'@ | Set-Content -Encoding Ascii (Join-Path $bindgenWorkspace "Cargo.toml")
    "" | Set-Content -Encoding Ascii (Join-Path $bindgenWorkspace "lib.rs")
    Push-Location $bindgenWorkspace
    try {
        & $generator.Source --library $library --crate sanson_ffi --no-format --config $config --out-dir $output
        if ($LASTEXITCODE -ne 0) { throw "C# binding generation failed." }
    } finally {
        Pop-Location
    }

    Copy-Item $library, $pdfium -Destination $output -Force
} finally {
    Pop-Location
}
