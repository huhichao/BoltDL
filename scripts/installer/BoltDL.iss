; BoltDL Windows Installer (Inno Setup 6)
; Lightweight (~1.3 MB), per-user install (no UAC required), user-selectable folder,
; Desktop & Start Menu shortcuts, boltdl:// protocol registration, clean uninstall.

#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif

#ifndef BinDir
  #define BinDir "..\..\target\x86_64-pc-windows-msvc\release"
#endif

#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId={{8F3D2A91-6B4C-4E7A-9C12-4A8D7B2E5F01}
AppName=BoltDL
AppVersion={#AppVersion}
AppVerName=BoltDL {#AppVersion}
AppPublisher=huhichao
AppPublisherURL=https://github.com/huhichao/BoltDL
AppSupportURL=https://github.com/huhichao/BoltDL/issues
AppUpdatesURL=https://github.com/huhichao/BoltDL/releases
DefaultDirName={autopf}\BoltDL
DefaultGroupName=BoltDL
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutDir}
OutputBaseFilename=BoltDL-windows-x64-setup
SetupIconFile=..\..\assets\logo\dist\desktop\boltdl.ico
UninstallDisplayIcon={app}\BoltDL.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no
LanguageDetectionMethod=uilanguage
UsePreviousLanguage=no
ShowLanguageDialog=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if FileExists("ChineseSimplified.isl")
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"
#endif

[CustomMessages]
english.TaskDesktop=Create a &desktop shortcut
english.TaskAutostart=Start BoltDL automatically when Windows starts
english.LaunchAfterInstall=Launch BoltDL
#if FileExists("ChineseSimplified.isl")
chinesesimplified.TaskDesktop=创建桌面快捷方式(&D)
chinesesimplified.TaskAutostart=开机自动启动 BoltDL
chinesesimplified.LaunchAfterInstall=立即启动 BoltDL
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:TaskDesktop}"
Name: "autostart"; Description: "{cm:TaskAutostart}"; Flags: unchecked

[Files]
Source: "{#BinDir}\boltdl.exe"; DestDir: "{app}"; DestName: "BoltDL.exe"; Flags: ignoreversion
Source: "{#BinDir}\boltdl-cli.exe"; DestDir: "{app}"; DestName: "boltdl-cli.exe"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\BoltDL"; Filename: "{app}\BoltDL.exe"
Name: "{autodesktop}\BoltDL"; Filename: "{app}\BoltDL.exe"; Tasks: desktopicon

[Registry]
; Register boltdl:// custom URL protocol for browser extension wake-up
Root: HKCU; Subkey: "Software\Classes\boltdl"; ValueType: string; ValueName: ""; ValueData: "URL:BoltDL Protocol"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\boltdl"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\boltdl\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\BoltDL.exe"",0"
Root: HKCU; Subkey: "Software\Classes\boltdl\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\BoltDL.exe"" ""%1"""

; Optional auto-start at Windows login
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "BoltDL"; ValueData: """{app}\BoltDL.exe"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\BoltDL.exe"; Description: "{cm:LaunchAfterInstall}"; Flags: nowait postinstall skipifsilent
