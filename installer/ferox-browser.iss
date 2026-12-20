; Ferox Browser Windows Installer (Inno Setup 6)
#define MyAppVersion "1.2.2"

[Setup]
AppId={{B9F2B74E-6E41-4A1E-9C35-8D2B74E1F001}
AppName=Ferox Browser
AppVersion={#MyAppVersion}
AppVerName=Ferox Browser {#MyAppVersion}
AppPublisher=Ferox Browser
AppPublisherURL=https://github.com/bbnahihi/ferox-browser
AppSupportURL=https://github.com/bbnahihi/ferox-browser/issues
AppUpdatesURL=https://github.com/bbnahihi/ferox-browser/releases
DefaultDirName={autopf}\Ferox Browser
DefaultGroupName=Ferox Browser
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\dist
OutputBaseFilename=FeroxBrowser-Setup-{#MyAppVersion}-windows-x64
SetupIconFile=..\assets\ferox.ico
UninstallDisplayIcon={app}\ferox.ico
UninstallDisplayName=Ferox Browser
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "registerbrowser"; Description: "Register Ferox Browser in Windows Default Apps"; GroupDescription: "Windows Integration:"

[Files]
Source: "..\target\release\ferox-browser.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\ferox.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\sample-extensions\dark-boost\*"; DestDir: "{app}\sample-extensions\dark-boost"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Ferox Browser"; Filename: "{app}\ferox-browser.exe"; IconFilename: "{app}\ferox.ico"
Name: "{autodesktop}\Ferox Browser"; Filename: "{app}\ferox-browser.exe"; IconFilename: "{app}\ferox.ico"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\FeroxHTML"; ValueType: string; ValueName: ""; ValueData: "Ferox HTML Document"; Flags: uninsdeletekey; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Classes\FeroxHTML\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\ferox.ico,0"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Classes\FeroxHTML\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ferox-browser.exe"" ""%1"""; Tasks: registerbrowser

Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser"; ValueType: string; ValueName: ""; ValueData: "Ferox Browser"; Flags: uninsdeletekey; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\ferox.ico,0"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ferox-browser.exe"""; Tasks: registerbrowser

Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Ferox Browser"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Lightweight Chromium (WebView2) web browser in Rust with native AdBlock"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\ferox.ico,0"; Tasks: registerbrowser

Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "FeroxHTML"; Tasks: registerbrowser

Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xhtml"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".svg"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "FeroxHTML"; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities\FileAssociations"; ValueType: string; ValueName: ".webp"; ValueData: "FeroxHTML"; Tasks: registerbrowser

Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "FeroxBrowser"; ValueData: "Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities"; Flags: uninsdeletevalue; Tasks: registerbrowser
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\ferox-browser.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\ferox-browser.exe"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\ferox-browser.exe"; ValueType: string; ValueName: "Path"; ValueData: "{app}"
Root: HKA; Subkey: "Software\Classes\Applications\ferox-browser.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ferox-browser.exe"" ""%1"""; Flags: uninsdeletekey

[Run]
Filename: "{app}\ferox-browser.exe"; Description: "{cm:LaunchProgram,Ferox Browser}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\ferox-browser.exe"; Flags: nowait; Check: ShouldRelaunchAfterSilentUpdate

[Code]
const
  FEROX_APP_MUTEX = 'Local\FeroxBrowserSingleInstance_v1';

function WaitForFeroxMutexRelease(MaxWaitMs: Integer): Boolean;
var
  Elapsed: Integer;
begin
  Elapsed := 0;
  while CheckForMutexes(FEROX_APP_MUTEX) and (Elapsed < MaxWaitMs) do
  begin
    Sleep(250);
    Elapsed := Elapsed + 250;
  end;
  Result := not CheckForMutexes(FEROX_APP_MUTEX);
end;

function IsWebView2Installed: Boolean;
var
  Ver: String;
begin
  Result :=
    (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0')) or
    (RegQueryStringValue(HKLM, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0')) or
    (RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Ver) and (Ver <> '') and (Ver <> '0.0.0.0'));
end;

function InitializeSetup: Boolean;
var
  ErrCode: Integer;
begin
  Result := True;
  if WizardSilent then
  begin
    // Earlier releases may still hold the single-instance mutex briefly while
    // shutting down during silent auto-update. Wait up to 10 seconds before letting
    // CloseApplications=yes + CloseApplicationsFilter=*.exe handle any remaining process.
    WaitForFeroxMutexRelease(10000);
  end
  else
  begin
    // Interactive installs rely on CloseApplications=yes + CloseApplicationsFilter=*.exe
    // to prompt the user and close Ferox Browser cleanly when files are in use.
    if not IsWebView2Installed then
    begin
      if MsgBox(
        'Microsoft Edge WebView2 Runtime was not detected on this PC. Ferox Browser requires WebView2 Runtime to run.' + #13#10#13#10 +
        'Would you like to open the official Microsoft WebView2 Runtime download page now?',
        mbConfirmation, MB_YESNO) = IDYES then
      begin
        ShellExec('open', 'https://developer.microsoft.com/en-us/microsoft-edge/webview2/', '', '', SW_SHOWNORMAL, ewNoWait, ErrCode);
      end;
    end;
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := True;
  if UninstallSilent then
  begin
    WaitForFeroxMutexRelease(10000);
  end
  else
  begin
    while CheckForMutexes(FEROX_APP_MUTEX) do
    begin
      if MsgBox(
        'Ferox Browser is currently running. Please close Ferox Browser before uninstalling, then click Retry.',
        mbError, MB_RETRYCANCEL) = IDCANCEL then
      begin
        Result := False;
        Exit;
      end;
    end;
  end;
end;

function ShouldRelaunchAfterSilentUpdate: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
