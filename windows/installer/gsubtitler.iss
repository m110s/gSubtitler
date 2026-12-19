; Inno Setup 6 — gSubtitler for Windows.
; Built by CI (.github/workflows/windows.yml); by hand:
;   iscc /DAppVersion=1.0.8 /DStageDir=<folder with gsubtitler.exe and bin\> /DOutputDir=<out> gsubtitler.iss
; StageDir: gsubtitler.exe, bin\ (libmpv-2.dll, ffmpeg.exe, ffprobe.exe, 7z.exe + 7z.dll —
; the app looks there first) and licenses\.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef BuildTag
  #define BuildTag AppVersion
#endif
#ifndef StageDir
  #define StageDir "..\stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{8C2F4E71-3B5A-4D9C-A1E6-7F0B2D4C6E19}
AppName=gSubtitler
AppVersion={#AppVersion}
AppVerName=gSubtitler {#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisherURL=https://github.com/m110s/gSubtitler
AppSupportURL=https://github.com/m110s/gSubtitler/issues
DefaultDirName={autopf}\gSubtitler
DisableProgramGroupPage=yes
; No administrator needed (LocalAppData\Programs); the dialog also offers installing for all users
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile=..\assets\gsubtitler.ico
UninstallDisplayIcon={app}\gsubtitler.exe
UninstallDisplayName=gSubtitler
OutputDir={#OutputDir}
OutputBaseFilename=gSubtitler-{#BuildTag}-setup
Compression=lzma2/ultra64
SolidCompression=yes
; ISCC is 32-bit: ultra64 in its own process runs out of memory
LZMAUseSeparateProcess=yes
CloseApplications=yes
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "openwith"; Description: "Add gSubtitler to ""Open with"" for subtitles and videos"; GroupDescription: "File associations:"

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\gSubtitler"; Filename: "{app}\gsubtitler.exe"
Name: "{autodesktop}\gSubtitler"; Filename: "{app}\gsubtitler.exe"; Tasks: desktopicon

; Like the Linux .desktop file: listed under "Open with", never made the default app
[Registry]
Root: HKA; Subkey: "Software\Classes\gSubtitler.file"; ValueType: string; ValueName: ""; ValueData: "Subtitle or video"; Flags: uninsdeletekey; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\gSubtitler.file\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\gsubtitler.exe,0"; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\gSubtitler.file\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\gsubtitler.exe"" ""%1"""; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\Applications\gsubtitler.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\gsubtitler.exe"" ""%1"""; Flags: uninsdeletekey; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.srt\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.ass\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.ssa\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.sub\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.vtt\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.mkv\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.mp4\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.avi\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.mov\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.webm\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.m4v\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\.ts\OpenWithProgids"; ValueType: string; ValueName: "gSubtitler.file"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwith

[Run]
Filename: "{app}\gsubtitler.exe"; Description: "{cm:LaunchProgram,gSubtitler}"; Flags: nowait postinstall skipifsilent
