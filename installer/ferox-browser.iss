; Ferox Browser Windows Installer (Inno Setup 6)

[Setup]
AppId={{B9F2B74E-6E41-4A1E-9C35-8D2B74E1F001}
AppName=Ferox Browser
AppVersion=1.1.0
AppVerName=Ferox Browser 1.1.0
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
OutputBaseFilename=FeroxBrowser-Setup-1.1.0-windows-x64
SetupIconFile=..\assets\ferox.ico
UninstallDisplayIcon={app}\ferox.ico
UninstallDisplayName=Ferox Browser
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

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

[Run]
Filename: "{app}\ferox-browser.exe"; Description: "{cm:LaunchProgram,Ferox Browser}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\ferox-browser.exe"; Flags: nowait; Check: ShouldRelaunchAfterSilentUpdate

[Code]
function ShouldRelaunchAfterSilentUpdate: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
