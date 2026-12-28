; Built by release.ps1, which passes Version, Files (staging folder) and Output.
#define Name "Rustychromix"
#define Exe "rustychromix.exe"

[Setup]
; Never change the AppId: it is how updates find the installed version.
AppId={{6E0C7B52-3E0B-4C57-9C0F-6D5B6B1B7A41}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher={#Name}
VersionInfoVersion={#Version}
; Installs for the current user, so no administrator is needed.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#Name}
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
AppMutex=RustychromixRunning
LicenseFile=..\LICENSE.txt
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#Exe}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename=RustychromixSetup
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "{#Files}\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Check: NeedsWebView2

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Exe}"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Exe}"; Tasks: desktopicon

[Registry]
; Makes the browser selectable in Settings > Default apps.
Root: HKCU; Subkey: "Software\Classes\RustychromixHTML"; ValueType: string; ValueData: "{#Name} Document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\RustychromixHTML"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\RustychromixHTML\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "Software\Classes\RustychromixHTML\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"" ""%1"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}"; ValueType: string; ValueData: "{#Name}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#Name}"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A light web browser with built-in ad blocking"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "{#Name}"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "RustychromixHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "RustychromixHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "RustychromixHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\{#Name}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "RustychromixHTML"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#Name}"; ValueData: "Software\Clients\StartMenuInternet\{#Name}\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "Installing Microsoft Edge WebView2..."; Check: NeedsWebView2
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent

[CustomMessages]
en.DeleteData=Also delete your bookmarks, history and other browsing data?
ar.DeleteData=هل تريد أيضًا حذف الإشارات المرجعية وسجل التصفح وباقي بيانات التصفح؟

[Code]
function HasVersion(Root: Integer; Key: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root, Key + '\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;

function NeedsWebView2: Boolean;
begin
  Result := not (HasVersion(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients')
    or HasVersion(HKCU, 'Software\Microsoft\EdgeUpdate\Clients'));
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  Data := ExpandConstant('{localappdata}\Rustychromix');
  if (Step = usPostUninstall) and DirExists(Data) then
    if SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Data, True, True, True);
end;
