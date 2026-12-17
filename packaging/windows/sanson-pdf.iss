#define AppName "Sanson PDF"
#define PdfId "SansonPDF.WinUI.PDF"
#define ImageId "SansonPDF.WinUI.Image"
#define Capabilities "Software\SansonPDF\WinUI\Capabilities"

[Setup]
AppId={{5EBF4FCB-929F-42D0-87B5-235D7FA63BEC}
AppName={#AppName}
AppVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Sanson PDF
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
SetupIconFile=..\..\assets\app-icon\sanson.ico
UninstallDisplayIcon={app}\sanson-pdf.exe
OutputDir={#BundleDir}
OutputBaseFilename={#SetupName}
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
ChangesEnvironment=yes
WizardStyle=modern

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked
Name: addtopath; Description: "Add sanson-cli to my PATH"; Flags: unchecked

[Icons]
Name: "{userprograms}\Sanson PDF"; Filename: "{app}\sanson-pdf.exe"
Name: "{userdesktop}\Sanson PDF"; Filename: "{app}\sanson-pdf.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Sanson PDF (WinUI)"; ValueData: "{#Capabilities}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Sanson PDF"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "View and edit PDFs and create PDFs from images"
#sub RegisterExtension
Root: HKCU; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: "{#Extension}"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "Software\Classes\{#Extension}\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; Flags: uninsdeletevalue
#endsub
#define ProgId PdfId
#define Extension ".pdf"
#emit RegisterExtension
#define ProgId ImageId
#define Extension ".png"
#emit RegisterExtension
#define Extension ".jpg"
#emit RegisterExtension
#define Extension ".jpeg"
#emit RegisterExtension
#define Extension ".bmp"
#emit RegisterExtension
#define Extension ".gif"
#emit RegisterExtension
#define Extension ".tif"
#emit RegisterExtension
#define Extension ".tiff"
#emit RegisterExtension
#define Extension ".webp"
#emit RegisterExtension
#sub RegisterProgId
Root: HKCU; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueData: "Sanson PDF"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueData: """{app}\sanson-pdf.exe"",0"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueData: """{app}\sanson-pdf.exe"" ""%1"""
#endsub
#emit RegisterProgId
#define ProgId PdfId
#emit RegisterProgId

[Run]
Filename: "{app}\sanson-pdf.exe"; Description: "Launch Sanson PDF"; Flags: postinstall nowait skipifsilent
Filename: "ms-settings:defaultapps?registeredAppUser=Sanson%20PDF%20%28WinUI%29"; Description: "Make Sanson PDF my default PDF app"; Flags: postinstall shellexec nowait skipifsilent unchecked

[Code]
const
  SetupKey = 'Software\SansonPDF\Setup';

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  AppDir: String;
begin
  AppDir := ExpandConstant('{app}');
  Result := '';
  if FileExists(AppDir + '\sanson-pdf.exe') and
     not FileExists(AppDir + '\.sanson-winui-install') and
     not RegValueExists(HKCU, SetupKey, 'Installed') then
    Result := 'The install folder contains another copy of Sanson PDF. Move that copy before continuing.';
end;

procedure UpdateUserPath(AddEntry: Boolean);
var
  Entry, UserPath, OwnedEntry, Part: String;
  Parts: TArrayOfString;
  Index: Integer;
begin
  Entry := ExpandConstant('{app}\bin');
  UserPath := '';
  RegQueryStringValue(HKCU, 'Environment', 'Path', UserPath);
  Parts := StringSplit(UserPath, [';'], stAll);
  if AddEntry then begin
    for Index := 0 to GetArrayLength(Parts) - 1 do
      if CompareText(Trim(Parts[Index]), Entry) = 0 then
        Exit;
    if UserPath <> '' then
      UserPath := UserPath + ';';
    if RegWriteExpandStringValue(HKCU, 'Environment', 'Path', UserPath + Entry) then
      RegWriteStringValue(HKCU, SetupKey, 'PathEntry', Entry);
  end else if RegQueryStringValue(HKCU, SetupKey, 'PathEntry', OwnedEntry) then begin
    UserPath := '';
    for Index := 0 to GetArrayLength(Parts) - 1 do begin
      Part := Parts[Index];
      if (Part <> '') and (CompareText(Trim(Part), OwnedEntry) <> 0) then begin
        if UserPath <> '' then
          UserPath := UserPath + ';';
        UserPath := UserPath + Part;
      end;
    end;
    if RegWriteExpandStringValue(HKCU, 'Environment', 'Path', UserPath) then
      RegDeleteValue(HKCU, SetupKey, 'PathEntry');
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    RegWriteStringValue(HKCU, SetupKey, 'Installed', '1');
    UpdateUserPath(WizardIsTaskSelected('addtopath'));
    if FileExists(ExpandConstant('{app}\.sanson-winui-install')) then begin
      DeleteFile(ExpandConstant('{app}\register.ps1'));
      DeleteFile(ExpandConstant('{app}\.sanson-winui-install'));
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then begin
    UpdateUserPath(False);
    RegDeleteValue(HKCU, SetupKey, 'Installed');
    RegDeleteKeyIfEmpty(HKCU, SetupKey);
  end;
end;
