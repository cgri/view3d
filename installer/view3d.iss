; Inno Setup script for view3d. Build with installer\build.ps1, which passes AppVersion.
;
; Installs per user by default (no administrator rights needed); the first page offers an
; installation for all users instead. The "Select Additional Tasks" page offers to make
; view3d the default program for each supported file type.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "view3d"
#define AppExe "view3d.exe"

[Setup]
AppId={{CA2B86DF-95CE-466D-8262-39F834738440}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppComments=Lightweight 3D viewer for STL, 3MF, STEP and OBJ files
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\installer
OutputBaseFilename=view3d-setup-{#AppVersion}
SetupIconFile=..\assets\view3d.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ChangesAssociations=yes
CloseApplications=yes

[Tasks]
Name: assoc; Description: "Open these file types with view3d:"; GroupDescription: "File associations:"
Name: assoc\stl; Description: "STL models (.stl)"
Name: assoc\3mf; Description: "3MF models (.3mf)"
Name: assoc\step; Description: "STEP models (.step, .stp)"
; Unchecked by default: .obj is also the extension of compiler object files.
Name: assoc\obj; Description: "OBJ models (.obj)"; Flags: unchecked
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; --- Always: make view3d known to Windows. This only adds it to "Open with" lists and to
; --- Settings > Default apps; it does not change which program opens a file type.

; ProgIDs, one per format.
Root: HKA; Subkey: "Software\Classes\view3d.stl"; ValueType: string; ValueData: "STL 3D model"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\view3d.stl\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\view3d.stl\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\view3d.3mf"; ValueType: string; ValueData: "3MF 3D model"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\view3d.3mf\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\view3d.3mf\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\view3d.step"; ValueType: string; ValueData: "STEP CAD model"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\view3d.step\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\view3d.step\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\view3d.obj"; ValueType: string; ValueData: "OBJ 3D model"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\view3d.obj\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\view3d.obj\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""

; "Open with" entry for the executable itself.
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".stl"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".3mf"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".step"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".stp"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".obj"; ValueData: ""

; Capabilities: lists view3d under Settings > Apps > Default apps.
Root: HKA; Subkey: "Software\{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\{#AppName}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Lightweight 3D viewer for STL, 3MF, STEP and OBJ files"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".stl"; ValueData: "view3d.stl"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".3mf"; ValueData: "view3d.3mf"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".step"; ValueData: "view3d.step"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".stp"; ValueData: "view3d.step"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".obj"; ValueData: "view3d.obj"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "Software\{#AppName}\Capabilities"; Flags: uninsdeletevalue

; Lets "view3d" be started from the Run dialog.
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExe}"; ValueType: string; ValueData: "{app}\{#AppExe}"; Flags: uninsdeletekey

; --- Selected tasks only: offer view3d in "Open with" for the type. [Code] below also makes
; --- it the default program, remembering the previous default to restore on uninstall.
Root: HKA; Subkey: "Software\Classes\.stl\OpenWithProgids"; ValueType: string; ValueName: "view3d.stl"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc\stl
Root: HKA; Subkey: "Software\Classes\.3mf\OpenWithProgids"; ValueType: string; ValueName: "view3d.3mf"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc\3mf
Root: HKA; Subkey: "Software\Classes\.step\OpenWithProgids"; ValueType: string; ValueName: "view3d.step"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc\step
Root: HKA; Subkey: "Software\Classes\.stp\OpenWithProgids"; ValueType: string; ValueName: "view3d.step"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc\step
Root: HKA; Subkey: "Software\Classes\.obj\OpenWithProgids"; ValueType: string; ValueName: "view3d.obj"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc\obj

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent unchecked

[Code]
const
  UserChoiceKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\';

function ProgIdFor(Ext: String): String;
begin
  if (Ext = '.step') or (Ext = '.stp') then
    Result := 'view3d.step'
  else
    Result := 'view3d' + Ext;
end;

function TaskFor(Ext: String): String;
begin
  if Ext = '.stp' then
    Result := 'assoc\step'
  else
    Result := 'assoc\' + Copy(Ext, 2, Length(Ext) - 1);
end;

{ Windows 10/11 keep the user's own choice (made via "Open with > Always") in a hashed
  UserChoice key that installers cannot set. If one points elsewhere, our default is ignored. }
function OverriddenByUserChoice(Ext: String): Boolean;
var
  ProgId: String;
begin
  Result := RegQueryStringValue(HKCU, UserChoiceKey + Ext + '\UserChoice', 'ProgId', ProgId)
    and (CompareText(ProgId, ProgIdFor(Ext)) <> 0);
end;

const
  PreviousKey = 'Software\view3d\PreviousDefaults';

{ Makes view3d the default for Ext, remembering the previous default for uninstall. }
procedure SetDefault(Ext: String);
var
  Prev: String;
begin
  if RegQueryStringValue(HKA, 'Software\Classes\' + Ext, '', Prev)
     and (Prev <> '') and (CompareText(Prev, ProgIdFor(Ext)) <> 0)
     and not RegValueExists(HKA, PreviousKey, Ext) then
    RegWriteStringValue(HKA, PreviousKey, Ext, Prev);
  RegWriteStringValue(HKA, 'Software\Classes\' + Ext, '', ProgIdFor(Ext));
end;

{ Undoes SetDefault, unless another program has taken the file type over since. }
procedure RestoreDefault(Ext: String);
var
  Current, Prev: String;
begin
  if not RegQueryStringValue(HKA, 'Software\Classes\' + Ext, '', Current)
     or (CompareText(Current, ProgIdFor(Ext)) <> 0) then
    Exit;
  if RegQueryStringValue(HKA, PreviousKey, Ext, Prev) and (Prev <> '') then
    RegWriteStringValue(HKA, 'Software\Classes\' + Ext, '', Prev)
  else
    RegDeleteValue(HKA, 'Software\Classes\' + Ext, '');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Exts: array of String;
  Blocked, Mode: String;
  I, Code: Integer;
begin
  if CurStep <> ssPostInstall then
    Exit;
  Exts := ['.stl', '.3mf', '.step', '.stp', '.obj'];
  Blocked := '';
  for I := 0 to GetArrayLength(Exts) - 1 do
    if WizardIsTaskSelected(TaskFor(Exts[I])) then
    begin
      SetDefault(Exts[I]);
      if OverriddenByUserChoice(Exts[I]) then
        Blocked := Blocked + '  ' + Exts[I] + #13#10;
    end;
  if (Blocked = '') or WizardSilent then
    Exit;

  if IsAdminInstallMode then
    Mode := 'registeredAppMachine'
  else
    Mode := 'registeredAppUser';
  if MsgBox('Windows keeps your earlier choice of program for these file types:' + #13#10 + Blocked + #13#10 +
            'Windows only lets you change this yourself. Open Settings > Default apps for view3d now?',
            mbConfirmation, MB_YESNO) = IDYES then
    ShellExec('open', 'ms-settings:defaultapps?' + Mode + '=view3d', '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Exts: array of String;
  I: Integer;
begin
  Exts := ['.stl', '.3mf', '.step', '.stp', '.obj'];
  { usUninstall runs before the uninstaller deletes Software\view3d (with PreviousDefaults). }
  if CurUninstallStep = usUninstall then
    for I := 0 to GetArrayLength(Exts) - 1 do
      RestoreDefault(Exts[I]);
  { Afterwards, leave no empty extension keys behind. }
  if CurUninstallStep = usPostUninstall then
    for I := 0 to GetArrayLength(Exts) - 1 do
    begin
      RegDeleteKeyIfEmpty(HKA, 'Software\Classes\' + Exts[I] + '\OpenWithProgids');
      RegDeleteKeyIfEmpty(HKA, 'Software\Classes\' + Exts[I]);
    end;
end;
