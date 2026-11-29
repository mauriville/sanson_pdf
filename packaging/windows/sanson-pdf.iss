#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "Sanson PDF"
#define MyAppPublisher "Mauricio Villegas"

[Setup]
AppId={{F545DC40-53AD-44B0-889B-B58EC6EEBAEB}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\Sanson PDF
DefaultGroupName={#MyAppName}
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\sanson-pdf.exe
SetupIconFile=..\..\assets\app-icon\sanson.ico
OutputDir=..\..\target\bundle
OutputBaseFilename=Sanson-PDF-{#MyAppVersion}-win-x64-setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
MinVersion=10.0
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked
Name: "openDefaultApps"; Description: "Open Windows Default Apps settings after setup"; GroupDescription: "PDF files:"; Flags: unchecked

[Files]
Source: "..\..\target\bundle\win-x64\sanson-pdf.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\bundle\win-x64\sanson-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\bundle\win-x64\pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Sanson PDF"; Filename: "{app}\sanson-pdf.exe"
Name: "{autodesktop}\Sanson PDF"; Filename: "{app}\sanson-pdf.exe"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Sanson PDF"; ValueData: "Software\MauricioVillegas\Sanson PDF\Capabilities"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "Software\MauricioVillegas\Sanson PDF\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Sanson PDF"
Root: HKLM; Subkey: "Software\MauricioVillegas\Sanson PDF\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Read and edit PDF documents"
Root: HKLM; Subkey: "Software\MauricioVillegas\Sanson PDF\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "SansonPDF"
Root: HKLM; Subkey: "Software\Classes\SansonPDF"; ValueType: string; ValueName: ""; ValueData: "Sanson PDF document"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\SansonPDF\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\sanson-pdf.exe,0"
Root: HKLM; Subkey: "Software\Classes\SansonPDF\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\sanson-pdf.exe"" ""%1"""
Root: HKLM; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "SansonPDF"; ValueData: ""; Flags: uninsdeletevalue
Root: HKLM; Subkey: "Software\Classes\Applications\sanson-pdf.exe\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""; Flags: uninsdeletevalue

[Run]
Filename: "{app}\sanson-pdf.exe"; Description: "Launch Sanson PDF"; Flags: postinstall nowait skipifsilent
Filename: "explorer.exe"; Parameters: "ms-settings:defaultapps"; Description: "Open Default Apps settings to choose Sanson PDF for PDFs"; Flags: postinstall shellexec nowait skipifsilent; Tasks: openDefaultApps
