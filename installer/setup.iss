; LaptopVBass — Option A Decoupled Inno Setup 6 Installer Script
; Bundles:
;   1. LaptopVBass.exe              (MIT, built from PoorSstudent/LaptopVBass)
;   2. LaptopVBass.dll              (MIT, fetched from PoorSstudent/LaptopVBass-Core)
;   3. EqualizerAPO64.exe           (GPL v2, official unmodified Equalizer APO installer)
;   4. LICENSE                      (MIT)
;   5. THIRD_PARTY_NOTICES.txt      (MIT + GPL v2 + crate attributions)
;
; Zero autostart registry keys are created by this installer.

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0-alpha"
#endif

#ifndef OutputBaseName
  #define OutputBaseName "LaptopVBass-Setup-" + MyAppVersion + "-win64"
#endif

#ifndef AppExePath
  #define AppExePath "..\target\release\LaptopVBass.exe"
#endif

#ifndef CoreDllPath
  #define CoreDllPath "deps\LaptopVBass.dll"
#endif

#ifndef EqApoInstallerPath
  #define EqApoInstallerPath "deps\EqualizerAPO64.exe"
#endif

[Setup]
AppId={{9B7C4F12-6E3A-4D8E-A510-2C4B7E9D1F30}
AppName=LaptopVBass
AppVersion={#MyAppVersion}
AppVerName=LaptopVBass {#MyAppVersion}
AppPublisher=LaptopVBass Contributors
AppPublisherURL=https://github.com/PoorSstudent/LaptopVBass
AppSupportURL=https://github.com/PoorSstudent/LaptopVBass/issues
AppUpdatesURL=https://github.com/PoorSstudent/LaptopVBass/releases
DefaultDirName={autopf}\LaptopVBass
DefaultGroupName=LaptopVBass
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename={#OutputBaseName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
UninstallDisplayIcon={app}\LaptopVBass.exe
CloseApplications=yes
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Core GUI application and legal notices
Source: "{#AppExePath}"; DestDir: "{app}"; DestName: "LaptopVBass.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

; Staged dependencies handled dynamically in [Code]
Source: "{#CoreDllPath}"; DestDir: "{tmp}"; DestName: "LaptopVBass.dll"; Flags: deleteafterinstall
Source: "{#EqApoInstallerPath}"; DestDir: "{tmp}"; DestName: "EqualizerAPO64.exe"; Flags: deleteafterinstall; Check: ShouldBundleRunEqualizerApo

[Icons]
Name: "{group}\LaptopVBass"; Filename: "{app}\LaptopVBass.exe"
Name: "{group}\Third-Party Notices"; Filename: "{app}\THIRD_PARTY_NOTICES.txt"
Name: "{group}\{cm:UninstallProgram,LaptopVBass}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LaptopVBass"; Filename: "{app}\LaptopVBass.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\LaptopVBass.exe"; Description: "{cm:LaunchProgram,LaptopVBass}"; Flags: nowait postinstall skipifsilent; Check: ShouldLaunchAfterInstall

[UninstallRun]
; Separate independent steps so a locked DLL never blocks restoring config.txt.
Filename: "{cmd}"; Parameters: "/C if exist ""{code:GetBackupConfigPath}"" copy /Y ""{code:GetBackupConfigPath}"" ""{code:GetLiveConfigPath}"" >nul"; Flags: runhidden; RunOnceId: "RestoreApoConfigBackup"; Check: ShouldRestoreApoBackupOnUninstall
Filename: "{cmd}"; Parameters: "/C if exist ""{code:GetManagedConfigPath}"" del /F /Q ""{code:GetManagedConfigPath}"" >nul 2>&1"; Flags: runhidden; RunOnceId: "RemoveManagedConfig"; Check: ShouldRestoreApoBackupOnUninstall
Filename: "{cmd}"; Parameters: "/C if exist ""{code:GetVstDllPath}"" del /F /Q ""{code:GetVstDllPath}"" >nul 2>&1"; Flags: runhidden; RunOnceId: "RemoveVstDll"; Check: ShouldRestoreApoBackupOnUninstall
Filename: "{cmd}"; Parameters: "/C del /F /Q ""{code:GetVstOldGlobPath}"" >nul 2>&1"; Flags: runhidden; RunOnceId: "RemoveStaleVstOld"; Check: ShouldRestoreApoBackupOnUninstall

[Code]
const
  MOVEFILE_DELAY_UNTIL_REBOOT = 4;

function MoveFileExW(lpExistingFileName: String; lpNewFileName: Longint; dwFlags: DWORD): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';

var
  ApoMissingAtInit: Boolean;
  ApoInstallFailed: Boolean;
  InstalledApoThisRun: Boolean;
  UninstallRestoreChecked: Boolean;
  UninstallRestoreDecision: Boolean;

function GetApoInstallDir(): String;
var
  DirPath: String;
begin
  Result := '';
  if RegQueryStringValue(HKLM64, 'SOFTWARE\EqualizerAPO', 'InstallPath', DirPath) then
  begin
    DirPath := RemoveBackslashUnlessRoot(Trim(DirPath));
    if (DirPath <> '') and DirExists(DirPath) then
    begin
      Result := DirPath;
      Exit;
    end;
  end;

  if RegQueryStringValue(HKLM32, 'SOFTWARE\WOW6432Node\EqualizerAPO', 'InstallPath', DirPath) then
  begin
    DirPath := RemoveBackslashUnlessRoot(Trim(DirPath));
    if (DirPath <> '') and DirExists(DirPath) then
    begin
      Result := DirPath;
      Exit;
    end;
  end;

  if DirExists(ExpandConstant('{pf64}\EqualizerAPO')) then
  begin
    Result := ExpandConstant('{pf64}\EqualizerAPO');
    Exit;
  end;

  if DirExists('D:\Program Files\EqualizerAPO') then
  begin
    Result := 'D:\Program Files\EqualizerAPO';
    Exit;
  end;
end;

function ShouldBundleRunEqualizerApo(): Boolean;
begin
  Result := ApoMissingAtInit;
end;

function ShouldLaunchAfterInstall(): Boolean;
begin
  Result := not ApoInstallFailed;
end;

function InitializeSetup(): Boolean;
begin
  ApoMissingAtInit := (GetApoInstallDir() = '');
  ApoInstallFailed := False;
  InstalledApoThisRun := False;
  Result := True;
end;

function RunHiddenCommand(const ExeName, Params: String): Integer;
var
  ResultCode: Integer;
begin
  ResultCode := -1;
  if Exec(ExeName, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Result := ResultCode
  else
    Result := -1;
end;

procedure CleanupOldVstBackups(const VstDir: String);
var
  FindRec: TFindRec;
  OldPath: String;
begin
  if FindFirst(VstDir + '\LaptopVBass.dll.old*', FindRec) then
  begin
    try
      repeat
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
        begin
          OldPath := VstDir + '\' + FindRec.Name;
          DeleteFile(OldPath);
        end;
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
  end;
end;

procedure RemoveNoisyEqApoEditorShortcuts();
var
  FindRec: TFindRec;
  ProgramsDir: String;
  FolderPath: String;
  EditorLink: String;
begin
  ProgramsDir := ExpandConstant('{commonprograms}');
  if FindFirst(ProgramsDir + '\Equalizer APO*', FindRec) then
  begin
    try
      repeat
        if (FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
        begin
          if (FindRec.Name <> '.') and (FindRec.Name <> '..') then
          begin
            FolderPath := ProgramsDir + '\' + FindRec.Name;
            EditorLink := FolderPath + '\Configuration Editor.lnk';
            if FileExists(EditorLink) then
              DeleteFile(EditorLink);
          end;
        end;
      until not FindNext(FindRec);
    finally
      FindClose(FindRec);
    end;
  end;
end;

procedure InstallVstAndPermissions(const ApoDir: String);
var
  VstDir: String;
  VstDllDest: String;
  VstDllOld: String;
  ConfigDir: String;
  ManagedCfg: String;
  SrcDll: String;
  Placeholder: String;
  IcaclsExe: String;
  Timestamp: String;
  Copied: Boolean;
  Rc: Integer;
begin
  VstDir := ApoDir + '\VSTPlugins';
  ConfigDir := ApoDir + '\config';
  VstDllDest := VstDir + '\LaptopVBass.dll';
  ManagedCfg := ConfigDir + '\LaptopVBass_managed.txt';
  SrcDll := ExpandConstant('{tmp}\LaptopVBass.dll');
  IcaclsExe := ExpandConstant('{sys}\icacls.exe');

  ForceDirectories(VstDir);
  ForceDirectories(ConfigDir);

  // Best-effort cleanup of any unlocked .old.* files left by prior in-use upgrades.
  CleanupOldVstBackups(VstDir);

  if FileExists(SrcDll) then
  begin
    Copied := FileCopy(SrcDll, VstDllDest, False);
    if not Copied then
    begin
      // Loaded VST2 DLLs can be renamed on Windows even while audiodg holds them open.
      // Use a unique timestamped suffix so repeated upgrades before reboot never collide.
      Timestamp := GetDateTimeString('yyyymmdd_hhnnss', '', '');
      VstDllOld := VstDir + '\LaptopVBass.dll.old.' + Timestamp;
      if RenameFile(VstDllDest, VstDllOld) then
      begin
        // Schedule automatic cleanup of the displaced locked DLL on next reboot.
        MoveFileExW(VstDllOld, 0, MOVEFILE_DELAY_UNTIL_REBOOT);
        Copied := FileCopy(SrcDll, VstDllDest, False);
      end;
    end;

    if not Copied then
    begin
      SuppressibleMsgBox(
        'Could not copy LaptopVBass.dll to "' + VstDllDest + '".' + #13#10 +
        'It may be locked by Windows Audio. Please restart Windows Audio or reboot and re-run setup, ' +
        'or import the DLL manually from LaptopVBass Settings.',
        mbError, MB_OK, IDOK
      );
    end
    else
    begin
      // Clear any explicit DENY ACE for LOCAL SERVICE and grant RX via locale-independent SIDs:
      //   *S-1-5-19      = NT AUTHORITY\LOCAL SERVICE (audiodg.exe)
      //   *S-1-5-32-545  = BUILTIN\Users
      RunHiddenCommand(IcaclsExe, '"' + VstDllDest + '" /remove:d *S-1-5-19');
      Rc := RunHiddenCommand(
        IcaclsExe,
        '"' + VstDllDest + '" /grant *S-1-5-19:(RX) /grant *S-1-5-32-545:(RX)'
      );
      if Rc <> 0 then
      begin
        SuppressibleMsgBox(
          'Warning: failed to set permissions on LaptopVBass.dll (icacls exit code ' + IntToStr(Rc) + ').' + #13#10 +
          'You can repair permissions later with one click inside LaptopVBass Settings.',
          mbInformation, MB_OK, IDOK
        );
      end;
    end;
  end;

  // Pre-create LaptopVBass_managed.txt only when absent so existing tuning is preserved.
  if not FileExists(ManagedCfg) then
  begin
    Placeholder :=
      '# LaptopVBass managed configuration (auto-updated by LaptopVBass GUI)' + #13#10 +
      '# Safe to edit via LaptopVBass. Original config.txt is kept intact.' + #13#10;
    SaveStringToFile(ManagedCfg, Placeholder, False);
  end;

  // Grant Users Modify (*S-1-5-32-545:(M)) so daily GUI tuning needs zero UAC prompts,
  // and grant LOCAL SERVICE Read+Execute (*S-1-5-19:(RX)) so audiodg.exe can read it.
  Rc := RunHiddenCommand(
    IcaclsExe,
    '"' + ManagedCfg + '" /grant *S-1-5-32-545:(M) /grant *S-1-5-19:(RX)'
  );
  if Rc <> 0 then
  begin
    SuppressibleMsgBox(
      'Warning: failed to set permissions on LaptopVBass_managed.txt (icacls exit code ' + IntToStr(Rc) + ').' + #13#10 +
      'Daily tuning may prompt for administrator rights until repaired in Settings.',
      mbInformation, MB_OK, IDOK
    );
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  EqApoExe: String;
  ApoDir: String;
  ResultCode: Integer;
  ExecOk: Boolean;
begin
  if CurStep = ssPostInstall then
  begin
    // Step 1: Install official unmodified Equalizer APO only if missing.
    // Use SW_SHOWNORMAL because Equalizer APO 1.4+ NSIS /S may invoke DeviceSelector.exe
    // via ExecWait; hiding it with SW_HIDE can deadlock setup invisibly.
    if ApoMissingAtInit then
    begin
      EqApoExe := ExpandConstant('{tmp}\EqualizerAPO64.exe');
      if FileExists(EqApoExe) then
      begin
        if not WizardSilent then
        begin
          SuppressibleMsgBox(
            'Equalizer APO is not yet installed and will now be installed.' + #13#10 +
            'If the Equalizer APO Device Selector window opens, check your built-in laptop speakers, ' +
            'click OK/Close to finish, and setup will continue automatically.',
            mbInformation, MB_OK, IDOK
          );
        end;

        ResultCode := -1;
        ExecOk := Exec(EqApoExe, '/S', '', SW_SHOWNORMAL, ewWaitUntilTerminated, ResultCode);
        if ExecOk and (ResultCode = 0) then
        begin
          InstalledApoThisRun := True;
          RemoveNoisyEqApoEditorShortcuts();
        end
        else
        begin
          ApoInstallFailed := True;
          SuppressibleMsgBox(
            'Equalizer APO installation did not finish cleanly (exit code ' + IntToStr(ResultCode) + ').' + #13#10 +
            'LaptopVBass GUI has been installed, but plugin deployment was skipped.' + #13#10 +
            'Install Equalizer APO manually from https://sourceforge.net/projects/equalizerapo/ ' +
            'and then re-run this setup or install LaptopVBass.dll in Settings.',
            mbError, MB_OK, IDOK
          );
          Exit;
        end;
      end;
    end;

    // Step 2: Dynamically resolve Equalizer APO path (supports C:\, D:\, or custom dirs).
    ApoDir := GetApoInstallDir();
    if ApoDir = '' then
    begin
      ApoInstallFailed := True;
      SuppressibleMsgBox(
        'Equalizer APO installation directory could not be detected after setup.' + #13#10 +
        'Please install Equalizer APO from https://sourceforge.net/projects/equalizerapo/ ' +
        'and then launch LaptopVBass to locate it manually.',
        mbError, MB_OK, IDOK
      );
      Exit;
    end;

    // Step 3: Deploy LaptopVBass.dll + managed config + locale-proof SID ACLs.
    InstallVstAndPermissions(ApoDir);
  end;
end;

function GetBackupConfigPath(Param: String): String;
var
  ApoDir: String;
begin
  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
    Result := ''
  else
    Result := ApoDir + '\config\config.txt.laptopvbass.bak';
end;

function GetLiveConfigPath(Param: String): String;
var
  ApoDir: String;
begin
  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
    Result := ''
  else
    Result := ApoDir + '\config\config.txt';
end;

function GetManagedConfigPath(Param: String): String;
var
  ApoDir: String;
begin
  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
    Result := ''
  else
    Result := ApoDir + '\config\LaptopVBass_managed.txt';
end;

function GetVstDllPath(Param: String): String;
var
  ApoDir: String;
begin
  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
    Result := ''
  else
    Result := ApoDir + '\VSTPlugins\LaptopVBass.dll';
end;

function GetVstOldGlobPath(Param: String): String;
var
  ApoDir: String;
begin
  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
    Result := ''
  else
    Result := ApoDir + '\VSTPlugins\LaptopVBass.dll.old*';
end;

function ShouldRestoreApoBackupOnUninstall(): Boolean;
var
  ApoDir: String;
  BakPath: String;
begin
  if UninstallRestoreChecked then
  begin
    Result := UninstallRestoreDecision;
    Exit;
  end;

  UninstallRestoreChecked := True;
  UninstallRestoreDecision := False;

  ApoDir := GetApoInstallDir();
  if ApoDir = '' then
  begin
    Result := False;
    Exit;
  end;

  BakPath := ApoDir + '\config\config.txt.laptopvbass.bak';
  if FileExists(BakPath) and (not UninstallSilent) then
  begin
    UninstallRestoreDecision :=
      (MsgBox(
        'Restore your original Equalizer APO config.txt backup and remove ' +
        'LaptopVBass_managed.txt and LaptopVBass.dll?' + #13#10 + #13#10 +
        'Equalizer APO itself will NOT be uninstalled.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2
      ) = IDYES);
  end;

  Result := UninstallRestoreDecision;
end;
