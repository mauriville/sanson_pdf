param([switch]$Uninstall)

$ErrorActionPreference = "Stop"
$destination = Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "Programs\Sanson PDF"
$exe = Join-Path $destination "sanson-pdf.exe"
$marker = ".sanson-winui-install"
$link = Join-Path ([Environment]::GetFolderPath("Programs")) "Sanson PDF.lnk"
$appName = "Sanson PDF (WinUI)"
$capabilityPath = "Software\SansonPDF\WinUI\Capabilities"
$capabilities = "HKCU:\$capabilityPath"
$registered = "HKCU:\Software\RegisteredApplications"
$classes = "HKCU:\Software\Classes"
$associations = @{
    ".pdf" = "SansonPDF.WinUI.PDF"
    ".png" = "SansonPDF.WinUI.Image"
    ".jpg" = "SansonPDF.WinUI.Image"
    ".jpeg" = "SansonPDF.WinUI.Image"
    ".bmp" = "SansonPDF.WinUI.Image"
    ".gif" = "SansonPDF.WinUI.Image"
    ".tif" = "SansonPDF.WinUI.Image"
    ".tiff" = "SansonPDF.WinUI.Image"
    ".webp" = "SansonPDF.WinUI.Image"
}

function Assert-Closed {
    if (Get-Process -Name "sanson-pdf" -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
        throw "Close your installed copy of Sanson PDF before updating or uninstalling."
    }
}

function Set-RegistryString($Path, $Name, $Value) {
    if (!(Test-Path -LiteralPath $Path)) { New-Item -Path $Path -Force | Out-Null }
    if ($Name -eq "(default)") { Set-Item -LiteralPath $Path -Value $Value }
    else { New-ItemProperty -LiteralPath $Path -Name $Name -Value $Value -PropertyType String -Force | Out-Null }
}

if (Test-Path -LiteralPath $destination) {
    if (!(Test-Path -LiteralPath (Join-Path $destination $marker))) {
        throw "The install folder already exists and was not created by this script: $destination"
    }
}
Assert-Closed
$shell = New-Object -ComObject WScript.Shell

if ($Uninstall) {
    foreach ($shortcutPath in @($link, (Join-Path ([Environment]::GetFolderPath("Programs")) "$appName.lnk"))) {
        if ((Test-Path -LiteralPath $shortcutPath) -and $shell.CreateShortcut($shortcutPath).TargetPath -eq $exe) {
            Remove-Item -LiteralPath $shortcutPath
        }
    }
    Remove-ItemProperty -LiteralPath $registered -Name $appName -ErrorAction SilentlyContinue
    foreach ($extension in $associations.Keys) {
        Remove-ItemProperty -LiteralPath "$classes\$extension\OpenWithProgids" `
            -Name $associations[$extension] -ErrorAction SilentlyContinue
    }
    foreach ($id in ($associations.Values | Select-Object -Unique)) {
        if (Test-Path -LiteralPath "$classes\$id") { Remove-Item -LiteralPath "$classes\$id" -Recurse }
    }
    if (Test-Path -LiteralPath $capabilities) { Remove-Item -LiteralPath $capabilities -Recurse }
    if (Test-Path -LiteralPath $destination) { Remove-Item -LiteralPath $destination -Recurse -Force }
    Write-Host "Sanson PDF removed. Your settings and signatures were kept."
} else {
    if (!(Test-Path -LiteralPath (Join-Path $PSScriptRoot "sanson-pdf.exe"))) {
        throw "Run this script from the published Sanson PDF folder."
    }
    if ($PSScriptRoot -ne $destination) {
        $stage = "$destination.new-" + [guid]::NewGuid().ToString("N")
        $backup = "$destination.old-" + [guid]::NewGuid().ToString("N")
        try {
            New-Item -ItemType Directory -Path $stage -Force | Out-Null
            Get-ChildItem -LiteralPath $PSScriptRoot -Force | Copy-Item -Destination $stage -Recurse -Force
            Set-Content -LiteralPath (Join-Path $stage $marker) -Value "Sanson PDF WinUI"
            Assert-Closed
            if (Test-Path -LiteralPath $destination) { Move-Item -LiteralPath $destination -Destination $backup }
            try {
                Move-Item -LiteralPath $stage -Destination $destination
            } catch {
                if (Test-Path -LiteralPath $backup) { Move-Item -LiteralPath $backup -Destination $destination }
                throw
            }
            if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup -Recurse -Force }
        } finally {
            if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
        }
    }
    $shortcut = $shell.CreateShortcut($link)
    if ($shortcut.TargetPath -and $shortcut.TargetPath -ne $exe) {
        $link = Join-Path ([Environment]::GetFolderPath("Programs")) "$appName.lnk"
        $shortcut = $shell.CreateShortcut($link)
    }
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $destination
    $shortcut.Save()

    $command = '"{0}" "%1"' -f $exe
    foreach ($extension in $associations.Keys) {
        $id = $associations[$extension]
        Set-RegistryString "$capabilities\FileAssociations" $extension $id
        Set-RegistryString "$classes\$extension\OpenWithProgids" $id ""
        Set-RegistryString "$classes\$id" "(default)" "Sanson PDF"
        Set-RegistryString "$classes\$id\DefaultIcon" "(default)" "$exe,0"
        Set-RegistryString "$classes\$id\shell\open\command" "(default)" $command
    }
    Set-RegistryString $capabilities "ApplicationName" "Sanson PDF"
    Set-RegistryString $capabilities "ApplicationDescription" "View and edit PDFs and create PDFs from images"
    Set-RegistryString $registered $appName $capabilityPath
    Write-Host "Installed for the current user: $exe"
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SansonShell {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int eventId, uint flags, IntPtr first, IntPtr second);
}
'@
[SansonShell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
