[Setup]
AppName=Grabador
AppVersion=0.1.0
DefaultDirName={autopf}\Grabador
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.18362
OutputDir=salida
OutputBaseFilename=Instalar-Grabador
Compression=lzma2
SolidCompression=yes
DisableProgramGroupPage=yes

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "Crear acceso directo en el escritorio"

[Files]
Source: "target\release\grabador.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Grabador"; Filename: "{app}\grabador.exe"
Name: "{autodesktop}\Grabador"; Filename: "{app}\grabador.exe"; Tasks: escritorio

[Run]
Filename: "{app}\grabador.exe"; Description: "Abrir Grabador"; Flags: nowait postinstall skipifsilent
