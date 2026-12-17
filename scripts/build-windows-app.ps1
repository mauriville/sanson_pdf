param(
    [switch]$Install,
    [string]$Version,
    [string]$ArchiveName,
    [string]$InstallerName
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$parent = Join-Path $root "target/bundle"
$bundle = Join-Path $parent "Sanson PDF"
$stage = Join-Path $parent ("sanson-winui-" + [guid]::NewGuid().ToString("N"))
$stageArchive = "$stage.zip"
$project = Join-Path $root "windows/SansonPDF/SansonPDF.csproj"
$versionArgs = @()
if ($Version) { $versionArgs += "-p:Version=$Version" }
$setupStage = "$stage-setup"
if ($Install -and !$InstallerName) { throw "-Install requires -InstallerName." }
if ($InstallerName) {
    if (!$Version) { throw "-InstallerName requires -Version." }
    $compiler = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    $iscc = $compiler.Source
    if (!$iscc) {
        $iscc = @(
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
        ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    }
    if (!$iscc) { throw "Install Inno Setup 6 to build the Windows installer." }
}
& (Join-Path $PSScriptRoot "build-windows-core.ps1") -WithCli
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
    foreach ($file in @("sanson-pdf.exe", "sanson_ffi.dll", "pdfium.dll", "Microsoft.UI.Xaml.dll")) {
        if (!(Test-Path -LiteralPath (Join-Path $stage $file))) { throw "Publish is missing $file." }
    }
    if (Test-Path -LiteralPath (Join-Path $stage "coreclr.dll")) {
        throw "Expected a Native AOT publish, but found coreclr.dll."
    }

    $supportedLocales = @("en-US", "es-ES", "es-MX")
    foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File) {
        if ($file.Extension -eq ".pdb" -or
            (($file.Extension -eq ".mui" -or $file.Name -like "*.resources.dll") -and
                $file.DirectoryName -ne $stage -and $file.Directory.Name -notin $supportedLocales)) {
            Remove-Item -LiteralPath $file.FullName
        }
    }
    foreach ($directory in Get-ChildItem -LiteralPath $stage -Directory) {
        if (!(Get-ChildItem -LiteralPath $directory.FullName -Force)) {
            Remove-Item -LiteralPath $directory.FullName
        }
    }
    $cliDir = Join-Path $stage "bin"
    New-Item -ItemType Directory -Path $cliDir | Out-Null
    Copy-Item -LiteralPath (Join-Path $root "target/x86_64-pc-windows-msvc/release/sanson-cli.exe"), (Join-Path $stage "pdfium.dll") -Destination $cliDir
    if ($ArchiveName) {
        Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $stageArchive -CompressionLevel Optimal
    }
    if ($InstallerName) {
        $setupName = [IO.Path]::GetFileNameWithoutExtension($InstallerName)
        & $iscc "/DAppVersion=$Version" "/DPayloadDir=$stage" "/DBundleDir=$setupStage" "/DSetupName=$setupName" (Join-Path $root "packaging/windows/sanson-pdf.iss")
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed." }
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
    if ($InstallerName) {
        $installer = Join-Path $parent $InstallerName
        Move-Item -LiteralPath (Join-Path $setupStage $InstallerName) -Destination $installer -Force
        Write-Host "Windows installer: $installer"
    }
    if ($Install) {
        $setup = Start-Process -FilePath $installer -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -Wait -PassThru
        if ($setup.ExitCode -ne 0) { throw "Windows setup failed with exit code $($setup.ExitCode)." }
    }
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    if (Test-Path -LiteralPath $stageArchive) { Remove-Item -LiteralPath $stageArchive -Force }
    if (Test-Path -LiteralPath $setupStage) { Remove-Item -LiteralPath $setupStage -Recurse -Force }
}
