[Setup]
AppId=no.ogard.rista
AppName=Rísta
AppVersion={#AppVersion}
AppPublisher=Ogard Labs AS
AppComments=Experimental and unsigned. No automatic updates.
DefaultDirName={localappdata}\Programs\Rista
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
ChangesAssociations=yes
UninstallDisplayName=Rísta
UninstallDisplayIcon={app}\rista.exe
SetupIconFile=rista.ico
VersionInfoVersion={#AppVersion}

[Tasks]
Name: "protocol"; Description: "Open rista: links with Rísta"; Flags: unchecked; Check: ProtocolAvailable

[Files]
Source: "{#Binary}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Rísta"; Filename: "{app}\rista.exe"; AppUserModelID: "no.ogard.rista"

[Registry]
Root: HKCU; Subkey: "Software\Classes\no.ogard.rista.Markdown"; ValueType: string; ValueData: "Markdown note"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\no.ogard.rista.Markdown\DefaultIcon"; ValueType: string; ValueData: "{app}\rista.exe,0"
Root: HKCU; Subkey: "Software\Classes\no.ogard.rista.Markdown\shell\open\command"; ValueType: string; ValueData: """{app}\rista.exe"" --desktop-open ""%1"""
Root: HKCU; Subkey: "Software\Classes\.md"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "no.ogard.rista.Markdown"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.markdown"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "no.ogard.rista.Markdown"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\rista"; ValueType: string; ValueData: "URL:Rísta"; Flags: uninsdeletekey; Tasks: protocol
Root: HKCU; Subkey: "Software\Classes\rista"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Tasks: protocol
Root: HKCU; Subkey: "Software\Classes\rista\shell\open\command"; ValueType: string; ValueData: """{app}\rista.exe"" --desktop-open ""%1"""; Tasks: protocol

[Code]
function ProtocolAvailable: Boolean;
begin
  Result := not RegKeyExists(HKCR, 'rista');
end;
