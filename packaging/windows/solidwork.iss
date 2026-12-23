; Inno Setup script for the SolidWork installer on Windows.
; Built by the release workflow, once per architecture:
;   iscc /DVersion=1.0.0 /DArch=x64 /DSourceDir=target\x86_64-pc-windows-msvc\release /DOutputDir=dist packaging\windows\solidwork.iss
; Arch is x86, x64 or arm64.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{064A009D-D793-594F-AC04-CD565E9AA2A4}
AppName=SolidWork
AppVersion={#Version}
AppVerName=SolidWork {#Version}
AppPublisher=SolidWork
AppPublisherURL=https://github.com/DWI-INC/SolidWork
AppSupportURL=https://github.com/DWI-INC/SolidWork/issues
AppUpdatesURL=https://github.com/DWI-INC/SolidWork/releases
DefaultDirName={autopf}\SolidWork
DefaultGroupName=SolidWork
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename=SolidWork-{#Version}-windows-{#Arch}-setup
SetupIconFile=solidwork.ico
UninstallDisplayIcon={app}\solidwork.exe
UninstallDisplayName=SolidWork {#Version}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; installs for all users with admin rights, or just for the current user without them
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ChangesAssociations=yes
CloseApplications=yes
#if Arch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#elif Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#endif

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "assoc"; Description: "SolidWork-Dateien (.swprt, .pfprt, .swasm, .pfasm, .swdrw, .pfdrw, .prti, .swslice, .swcam, .swsim, .swsch, .swanim, .swmat, .swlib, .swrnd, .swwire, .swbom, .swproj, .swtpl, .swmacro, .swfrm, .swnote) mit SolidWork öffnen"; GroupDescription: "Dateizuordnungen:"
Name: "assocstep"; Description: "STEP-Dateien (.stp, .step, .p21) mit SolidWork öffnen"; GroupDescription: "Dateizuordnungen:"; Flags: unchecked
Name: "associmport"; Description: "Netz-, Creo- und DWG-Dateien (.stl, .obj, .prt, .asm, .dwg, .3mf, .gltf, .ply, .wrl, .drw, .dxf) mit SolidWork öffnen"; GroupDescription: "Dateizuordnungen:"; Flags: unchecked
Name: "assocautocad"; Description: "AutoCAD-Dateien (.dwt, .dws, .dwf, .dwfx, .dxe, .dst, .bak, .sv$, .dwl, .dwl2, .ctb, .stb, .pc3, .pmp, .lin, .pat, .shp, .shx, .lsp, .fas, .vlx, .arx, .scr, .cuix, .arg, .atc, .iges, .igs, .sat, .3ds) mit SolidWork öffnen"; GroupDescription: "Dateizuordnungen:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\solidwork.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\solidwork-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "solidwork.ico"; DestDir: "{app}"; Flags: ignoreversion
; document icons, one per file type (made by scripts/file-icons.sh)
Source: "..\..\assets\Icons\File-Extensions\ico\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion
#ifdef AssetsDir
Source: "{#AssetsDir}\*"; DestDir: "{app}\assets"; Flags: ignoreversion recursesubdirs createallsubdirs
#endif

[Icons]
Name: "{group}\SolidWork"; Filename: "{app}\solidwork.exe"; IconFilename: "{app}\solidwork.ico"
Name: "{group}\{cm:UninstallProgram,SolidWork}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\SolidWork"; Filename: "{app}\solidwork.exe"; IconFilename: "{app}\solidwork.ico"; Tasks: desktopicon

[Registry]
; one ProgID per file extension, each with its own icon from assets\Icons\File-Extensions,
; opened with solidwork.exe. The rows follow assets\Icons\File-Extensions\types.tsv.
; SolidWork's own file types (also .pf* of earlier versions) open with SolidWork by default
Root: HKA; Subkey: "Software\Classes\SolidWork.Part"; ValueType: string; ValueData: "SolidWork-Teil"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Part\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swprt.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Part\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swprt\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Part"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swprt"; ValueType: string; ValueData: "SolidWork.Part"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.PartLegacy"; ValueType: string; ValueData: "SolidWork-Teil (ältere Version)"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.PartLegacy\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pfprt.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.PartLegacy\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfprt\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.PartLegacy"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfprt"; ValueType: string; ValueData: "SolidWork.PartLegacy"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Assembly"; ValueType: string; ValueData: "SolidWork-Baugruppe"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Assembly\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swasm.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Assembly\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swasm\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Assembly"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swasm"; ValueType: string; ValueData: "SolidWork.Assembly"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.AssemblyLegacy"; ValueType: string; ValueData: "SolidWork-Baugruppe (ältere Version)"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.AssemblyLegacy\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pfasm.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.AssemblyLegacy\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfasm\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.AssemblyLegacy"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfasm"; ValueType: string; ValueData: "SolidWork.AssemblyLegacy"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Drawing"; ValueType: string; ValueData: "SolidWork-Zeichnung"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Drawing\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swdrw.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Drawing\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swdrw\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Drawing"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swdrw"; ValueType: string; ValueData: "SolidWork.Drawing"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.DrawingLegacy"; ValueType: string; ValueData: "SolidWork-Zeichnung (ältere Version)"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.DrawingLegacy\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pfdrw.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.DrawingLegacy\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfdrw\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.DrawingLegacy"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pfdrw"; ValueType: string; ValueData: "SolidWork.DrawingLegacy"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Idea"; ValueType: string; ValueData: "SolidWork-Idee"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Idea\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\prti.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Idea\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.prti\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Idea"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.prti"; ValueType: string; ValueData: "SolidWork.Idea"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Slice"; ValueType: string; ValueData: "SolidWork-Slicer-Projekt"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Slice\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swslice.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Slice\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swslice\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Slice"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swslice"; ValueType: string; ValueData: "SolidWork.Slice"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Cam"; ValueType: string; ValueData: "SolidWork-CNC-Projekt"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Cam\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swcam.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Cam\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swcam\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Cam"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swcam"; ValueType: string; ValueData: "SolidWork.Cam"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Sim"; ValueType: string; ValueData: "SolidWork-Simulation"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Sim\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swsim.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Sim\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swsim\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Sim"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swsim"; ValueType: string; ValueData: "SolidWork.Sim"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Schematic"; ValueType: string; ValueData: "SolidWork-Schaltplan"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Schematic\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swsch.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Schematic\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swsch\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Schematic"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swsch"; ValueType: string; ValueData: "SolidWork.Schematic"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Anim"; ValueType: string; ValueData: "SolidWork-Animation"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Anim\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swanim.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Anim\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swanim\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Anim"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swanim"; ValueType: string; ValueData: "SolidWork.Anim"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Material"; ValueType: string; ValueData: "SolidWork-Material"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Material\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swmat.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Material\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swmat\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Material"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swmat"; ValueType: string; ValueData: "SolidWork.Material"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Library"; ValueType: string; ValueData: "SolidWork-Bibliothek"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Library\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swlib.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Library\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swlib\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Library"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swlib"; ValueType: string; ValueData: "SolidWork.Library"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Render"; ValueType: string; ValueData: "SolidWork-Render-Projekt"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Render\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swrnd.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Render\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swrnd\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Render"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swrnd"; ValueType: string; ValueData: "SolidWork.Render"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Wiring"; ValueType: string; ValueData: "SolidWork-Verdrahtung"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Wiring\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swwire.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Wiring\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swwire\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Wiring"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swwire"; ValueType: string; ValueData: "SolidWork.Wiring"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Bom"; ValueType: string; ValueData: "SolidWork-Stückliste"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Bom\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swbom.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Bom\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swbom\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Bom"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swbom"; ValueType: string; ValueData: "SolidWork.Bom"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Project"; ValueType: string; ValueData: "SolidWork-Projekt"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Project\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swproj.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Project\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swproj\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swproj"; ValueType: string; ValueData: "SolidWork.Project"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Template"; ValueType: string; ValueData: "SolidWork-Vorlage"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Template\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swtpl.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Template\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swtpl\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Template"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swtpl"; ValueType: string; ValueData: "SolidWork.Template"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Macro"; ValueType: string; ValueData: "SolidWork-Makro"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Macro\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swmacro.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Macro\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swmacro\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Macro"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swmacro"; ValueType: string; ValueData: "SolidWork.Macro"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Format"; ValueType: string; ValueData: "SolidWork-Format"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Format\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swfrm.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Format\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swfrm\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Format"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swfrm"; ValueType: string; ValueData: "SolidWork.Format"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Notebook"; ValueType: string; ValueData: "SolidWork-Notizbuch"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Notebook\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\swnote.ico"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\SolidWork.Notebook\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swnote\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Notebook"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.swnote"; ValueType: string; ValueData: "SolidWork.Notebook"; Flags: uninsdeletevalue; Tasks: assoc
; STEP, mesh, Creo and DWG files: SolidWork is offered under "Öffnen mit"; the icon shows once it is the default
Root: HKA; Subkey: "Software\Classes\SolidWork.Stp"; ValueType: string; ValueData: "STEP-Modell"; Flags: uninsdeletekey; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Stp\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\stp.ico"; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Stp\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\.stp\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Stp"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Step"; ValueType: string; ValueData: "STEP-Modell"; Flags: uninsdeletekey; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Step\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\step.ico"; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Step\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\.step\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Step"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.P21"; ValueType: string; ValueData: "STEP-Modell"; Flags: uninsdeletekey; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.P21\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\p21.ico"; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.P21\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\.p21\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.P21"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocstep
Root: HKA; Subkey: "Software\Classes\SolidWork.Stl"; ValueType: string; ValueData: "STL-Netz"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Stl\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\stl.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Stl\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.stl\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Stl"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Obj"; ValueType: string; ValueData: "OBJ-Netz"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Obj\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\obj.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Obj\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.obj\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Obj"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoPart"; ValueType: string; ValueData: "Creo-Teil"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoPart\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\prt.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoPart\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.prt\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.CreoPart"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoAssembly"; ValueType: string; ValueData: "Creo-Baugruppe"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoAssembly\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\asm.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoAssembly\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.asm\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.CreoAssembly"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwg"; ValueType: string; ValueData: "DWG-Zeichnung"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwg\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwg.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwg\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.dwg\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwg"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeMf"; ValueType: string; ValueData: "3MF-Modell"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeMf\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\3mf.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeMf\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.3mf\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.ThreeMf"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Gltf"; ValueType: string; ValueData: "glTF-Modell"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Gltf\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\gltf.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Gltf\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.gltf\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Gltf"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Ply"; ValueType: string; ValueData: "PLY-Netz"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Ply\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\ply.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Ply\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.ply\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Ply"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Vrml"; ValueType: string; ValueData: "VRML-Modell"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Vrml\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\wrl.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Vrml\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.wrl\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Vrml"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoDrawing"; ValueType: string; ValueData: "Creo-Zeichnung"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoDrawing\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\drw.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.CreoDrawing\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.drw\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.CreoDrawing"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxf"; ValueType: string; ValueData: "DXF-Zeichnung"; Flags: uninsdeletekey; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxf\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dxf.ico"; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxf\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: associmport
Root: HKA; Subkey: "Software\Classes\.dxf\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dxf"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associmport
; AutoCAD drawing, support and program files: offered under "Öffnen mit"
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwt"; ValueType: string; ValueData: "AutoCAD-Zeichnungsvorlage"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwt\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwt.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwt\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dwt\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwt"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dws"; ValueType: string; ValueData: "AutoCAD-Zeichnungsstandards"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dws\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dws.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dws\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dws\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dws"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwf"; ValueType: string; ValueData: "DWF-Datei"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwf\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwf.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwf\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dwf\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwf"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwfx"; ValueType: string; ValueData: "DWFx-Datei"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwfx\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwfx.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwfx\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dwfx\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwfx"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxe"; ValueType: string; ValueData: "AutoCAD-Datenextraktion"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxe\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dxe.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dxe\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dxe\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dxe"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dst"; ValueType: string; ValueData: "AutoCAD-Planungssatz"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dst\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dst.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dst\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dst\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dst"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Bak"; ValueType: string; ValueData: "Zeichnungssicherung"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Bak\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\bak.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Bak\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.bak\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Bak"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Autosave"; ValueType: string; ValueData: "AutoCAD-Autosicherung"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Autosave\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\sv$.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Autosave\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.sv$\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Autosave"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl"; ValueType: string; ValueData: "AutoCAD-Zeichnungssperre"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwl.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dwl\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwl"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl2"; ValueType: string; ValueData: "AutoCAD-Zeichnungssperre"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl2\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\dwl2.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Dwl2\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.dwl2\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Dwl2"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Ctb"; ValueType: string; ValueData: "Farbabhängige Plotstiltabelle"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Ctb\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\ctb.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Ctb\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.ctb\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Ctb"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Stb"; ValueType: string; ValueData: "Benannte Plotstiltabelle"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Stb\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\stb.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Stb\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.stb\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Stb"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pc3"; ValueType: string; ValueData: "Plotterkonfiguration"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pc3\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pc3.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pc3\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.pc3\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Pc3"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pmp"; ValueType: string; ValueData: "Plotter-Modellparameter"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pmp\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pmp.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pmp\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.pmp\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Pmp"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lin"; ValueType: string; ValueData: "Linientyp-Definition"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lin\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\lin.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lin\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.lin\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Lin"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pat"; ValueType: string; ValueData: "Schraffurmuster"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pat\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\pat.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Pat\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.pat\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Pat"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shp"; ValueType: string; ValueData: "AutoCAD-Shape-Quelle"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shp\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\shp.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shp\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.shp\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Shp"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shx"; ValueType: string; ValueData: "AutoCAD-Shape-/Schriftdatei"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shx\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\shx.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Shx\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.shx\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Shx"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lsp"; ValueType: string; ValueData: "AutoLISP-Programm"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lsp\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\lsp.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Lsp\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.lsp\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Lsp"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Fas"; ValueType: string; ValueData: "Kompiliertes AutoLISP"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Fas\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\fas.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Fas\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.fas\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Fas"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Vlx"; ValueType: string; ValueData: "Visual-LISP-Anwendung"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Vlx\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\vlx.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Vlx\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.vlx\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Vlx"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arx"; ValueType: string; ValueData: "ObjectARX-Anwendung"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arx\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\arx.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arx\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.arx\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Arx"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Scr"; ValueType: string; ValueData: "AutoCAD-Skript"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Scr\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\scr.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Scr\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.scr\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Scr"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Cuix"; ValueType: string; ValueData: "AutoCAD-Anpassungsdatei"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Cuix\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\cuix.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Cuix\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.cuix\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Cuix"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arg"; ValueType: string; ValueData: "AutoCAD-Profil"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arg\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\arg.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Arg\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.arg\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Arg"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Atc"; ValueType: string; ValueData: "Werkzeugpaletten-Katalog"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Atc\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\atc.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Atc\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.atc\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Atc"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Iges"; ValueType: string; ValueData: "IGES-Modell"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Iges\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\iges.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Iges\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.iges\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Iges"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Igs"; ValueType: string; ValueData: "IGES-Modell"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Igs\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\igs.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Igs\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.igs\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Igs"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Sat"; ValueType: string; ValueData: "ACIS-Modell"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Sat\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\sat.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.Sat\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.sat\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.Sat"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeDs"; ValueType: string; ValueData: "3D-Studio-Modell"; Flags: uninsdeletekey; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeDs\DefaultIcon"; ValueType: string; ValueData: "{app}\icons\3ds.ico"; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\SolidWork.ThreeDs\shell\open\command"; ValueType: string; ValueData: """{app}\solidwork.exe"" ""%1"""; Tasks: assocautocad
Root: HKA; Subkey: "Software\Classes\.3ds\OpenWithProgids"; ValueType: string; ValueName: "SolidWork.ThreeDs"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assocautocad

[Run]
Filename: "{app}\solidwork.exe"; Description: "{cm:LaunchProgram,SolidWork}"; Flags: nowait postinstall skipifsilent
