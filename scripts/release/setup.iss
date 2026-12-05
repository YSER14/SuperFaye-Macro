#define AppName "SuperFaye Launcher"
#define AppExe "superfaye-launcher.exe"
#define WebView2Installer "MicrosoftEdgeWebview2Setup.exe"

[Setup]
AppId=SuperFaye.Launcher
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=YSER14
AppPublisherURL=https://github.com/YSER14/SuperFaye-Macro
VersionInfoVersion={#AppVersion}
VersionInfoDescription={#AppName} Setup
DefaultDirName={localappdata}\Programs\SuperFaye Launcher
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\webui\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=..\..\dist
OutputBaseFilename=SuperFaye-Macro-{#ReleaseTag}-win64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\..\dist\{#WebView2Installer}"; Flags: dontcopy noencryption
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Dirs]
Name: "{app}\Plugins"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch SuperFaye Launcher"; WorkingDir: "{app}"; Flags: shellexec nowait postinstall skipifsilent

[Code]
const
  RuntimeKey = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function RuntimeVersionPresent(Root: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root, RuntimeKey, 'pv', Version) and
    (Version <> '') and (Version <> '0.0.0.0');
end;

function WebView2Installed: Boolean;
begin
  Result := RuntimeVersionPresent(HKLM32) or RuntimeVersionPresent(HKLM64) or
    RuntimeVersionPresent(HKCU);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  if WebView2Installed then
    Exit;

  ExtractTemporaryFile('{#WebView2Installer}');
  if not Exec(ExpandConstant('{tmp}\{#WebView2Installer}'), '/silent /install',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    Result := Format('Could not start Microsoft WebView2 setup (error %d).', [ResultCode]);
    Exit;
  end;

  if not WebView2Installed then
    Result := Format('Microsoft WebView2 Runtime could not be installed (exit code %d). Check your internet connection and try again.', [ResultCode]);
end;
