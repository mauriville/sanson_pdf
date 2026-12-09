param(
    [switch]$Install,
    [string]$Version,
    [string]$ArchiveName
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
& (Join-Path $PSScriptRoot "build-windows-core.ps1")

$parent = Join-Path $root "target/bundle"
$bundle = Join-Path $parent "Sanson PDF"
$stage = Join-Path $parent ("sanson-winui-" + [guid]::NewGuid().ToString("N"))
$stageArchive = "$stage.zip"
$project = Join-Path $root "windows/SansonPDF/SansonPDF.csproj"
$versionArgs = @()
if ($Version) { $versionArgs += "-p:Version=$Version" }
try {
    dotnet publish $project -c Release -r win-x64 --self-contained true -o $stage @versionArgs
    if ($LASTEXITCODE -ne 0) { throw "WinUI publish failed." }

    # The unpackaged WinUI SDK builds these resources into TargetDir but does
    # not copy them to a custom dotnet publish directory.
    $buildOutput = dotnet msbuild $project -nologo -getProperty:TargetDir `
        -p:Configuration=Release -p:RuntimeIdentifier=win-x64 -p:SelfContained=true
    if ($LASTEXITCODE -ne 0) { throw "Could not locate the compiled WinUI resources." }
    foreach ($file in @("App.xbf", "MainWindow.xbf", "sanson-pdf.pri")) {
        Copy-Item -LiteralPath (Join-Path $buildOutput $file) -Destination $stage -Force
    }
    foreach ($file in @("sanson-pdf.exe", "sanson_ffi.dll", "pdfium.dll", "coreclr.dll", "Microsoft.UI.Xaml.dll")) {
        if (!(Test-Path -LiteralPath (Join-Path $stage $file))) { throw "Publish is missing $file." }
    }
    Copy-Item -LiteralPath (Join-Path $root "packaging/windows/register.ps1") -Destination $stage
    if ($ArchiveName) {
        Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $stageArchive -CompressionLevel Optimal
    }

    if (Test-Path -LiteralPath $bundle) {
        Remove-Item -LiteralPath $bundle -Recurse -Force
    }
    Move-Item -LiteralPath $stage -Destination $bundle
    Write-Host "Portable Windows app: $bundle"
    if ($ArchiveName) {
        $archive = Join-Path $parent $ArchiveName
        Move-Item -LiteralPath $stageArchive -Destination $archive -Force
        Write-Host "Portable Windows ZIP: $archive"
    }
    if ($Install) { & (Join-Path $bundle "register.ps1") }
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    if (Test-Path -LiteralPath $stageArchive) { Remove-Item -LiteralPath $stageArchive -Force }
}
