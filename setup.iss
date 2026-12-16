[Setup]
AppId=AvenziaGlassDock
AppName=Avenzia GlassDock
AppVersion={#Version}
AppPublisher=BestGameClips_
AppPublisherURL=https://github.com/BestGameClips/Avenzia-GlassDock
DefaultDirName={localappdata}\Programs\AvenziaGlassDock
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
OutputDir=dist
OutputBaseFilename=Avenzia-GlassDock-Setup
Compression=lzma2
WizardStyle=modern
UninstallDisplayIcon={app}\Avenzia-GlassDock.exe
CloseApplications=yes
RestartApplications=no
[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
[Tasks]
Name: "startup"; Description: "Lancer avec Windows"; Flags: unchecked
[Files]
Source: "dist\Avenzia-GlassDock.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{userprograms}\Avenzia GlassDock"; Filename: "{app}\Avenzia-GlassDock.exe"
Name: "{userprograms}\Restaurer la barre Windows"; Filename: "{app}\Avenzia-GlassDock.exe"; Parameters: "--restore"
Name: "{userstartup}\Avenzia GlassDock"; Filename: "{app}\Avenzia-GlassDock.exe"; Tasks: startup
[Run]
Filename: "{app}\Avenzia-GlassDock.exe"; Description: "Démarrer le dock (Ctrl+Alt+T pour la barre Windows)"; Flags: postinstall nowait skipifsilent unchecked
[UninstallRun]
Filename: "{app}\Avenzia-GlassDock.exe"; Parameters: "--restore"; Flags: waituntilterminated
[UninstallDelete]
Type: files; Name: "{localappdata}\AvenziaGlassDock\settings.txt"
Type: files; Name: "{localappdata}\AvenziaGlassDock\settings.tmp"
Type: files; Name: "{localappdata}\AvenziaGlassDock\settings.updates"
Type: dirifempty; Name: "{localappdata}\AvenziaGlassDock"
