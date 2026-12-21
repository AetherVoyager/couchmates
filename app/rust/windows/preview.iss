[Setup]
; This preview has its own uninstall entry and cannot upgrade the stable client.
AppId={{E4075B83-C238-4571-A801-CA06F6ED2916}
AppName=Couchmates Rust Preview
AppVersion={#Version}
AppPublisher=AetherVoyager
DefaultDirName={localappdata}\Programs\Couchmates Rust Preview
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=couchmates-rust-windows-setup
SetupIconFile=..\..\ui\windows\runner\resources\app_icon.ico
UninstallDisplayIcon={app}\app_icon.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#Bundle}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\Couchmates Rust Preview"; Filename: "{app}\couchmates-desktop.exe"; IconFilename: "{app}\app_icon.ico"

[Run]
Filename: "{app}\couchmates-desktop.exe"; Description: "Open Couchmates Rust Preview"; Flags: nowait postinstall skipifsilent
