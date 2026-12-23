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
; An update from inside the app is silent, and passes /REOPEN=1 for "Restart to update".
Filename: "{app}\couchmates-desktop.exe"; Flags: nowait; Check: Reopen

[Code]
const
  { The app holds this while it runs. The name is shared with app/rust/src/updater.rs. }
  RunningMutex = 'CouchmatesRustPreviewRunning';

function Reopen: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:REOPEN|0}') = '1');
end;

{ The app starts its update as it closes. Wait for it to go rather than
  replacing files in use. If a second window stays open, leave this version in
  place: the app offers the update again next time. }
function InitializeSetup: Boolean;
var
  Waited: Integer;
begin
  Waited := 0;
  while WizardSilent and CheckForMutexes(RunningMutex) and (Waited < 60000) do begin
    Sleep(250);
    Waited := Waited + 250;
  end;
  Result := not CheckForMutexes(RunningMutex);
  while not Result and not WizardSilent do begin
    if MsgBox('Close Couchmates Rust Preview, then choose Retry.', mbError, MB_RETRYCANCEL) <> IDRETRY then
      Exit;
    Result := not CheckForMutexes(RunningMutex);
  end;
end;
