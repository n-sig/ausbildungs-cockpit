@echo off
setlocal
cd /d "%~dp0"

:: =========================================================================
::  Ausbildungs-Cockpit - 1-Klick-Start ueber http://localhost:8137
:: =========================================================================
::  Warum ueberhaupt ein lokaler Server?
::  Auf file:// ist isSecureContext = false. Damit sind File System Access
::  (Ordner-Anbindung an OneDrive), Service Worker, storage.persist() und
::  navigator.clipboard SAEMTLICH gesperrt. http://localhost gilt dagegen als
::  "potentially trustworthy origin" und ist ein vollwertiger Secure Context.
::
::  WICHTIG - der Port ist Teil des Origins:
::  http://localhost:8137 und http://localhost:8138 sind zwei verschiedene
::  Speicherbereiche. Ein Ausweichen auf einen anderen Port wuerde
::  localStorage, IndexedDB UND die Ordner-Verknuepfung schlagartig leer
::  aussehen lassen - also exakt wie erneuter Datenverlust. Deshalb wird hier
::  bei belegtem Port ABGEBROCHEN statt hochgezaehlt.
:: =========================================================================

set "PORT=8137"
set "URL=http://localhost:%PORT%/dropzone.html"
set "PROBE=http://127.0.0.1:%PORT%/dropzone.html"

echo.
echo   Ausbildungs-Cockpit wird gestartet ...
echo.

:: --- 0. Lokalen Stand mit GitHub synchronisieren (falls Git vorhanden) -----
::  Nur bei sauberem Arbeitsbaum: mit lokalen Aenderungen wuerde ein Pull
::  scheitern oder mischen - dann lieber gar nichts tun und Bescheid geben.
::
::  Frueher lud hier zusaetzlich ein PowerShell-Block dropzone.html ungeprueft
::  von raw.githubusercontent.com und ersetzte die lokale Datei, sobald sich
::  nur die Dateigroesse unterschied. Das war (a) eine Hintertuer: wer das
::  Upstream-Repo kontrolliert, haette Code mit Zugriff auf jeden hinterlegten
::  GitHub-Token verteilt, und (b) hat es lokale Aenderungen stillschweigend
::  ueberschrieben. Updates laufen jetzt ausschliesslich ueber git.
where git >nul 2>&1
if %ERRORLEVEL% EQU 0 (
    if exist ".git" (
        set "GIT_TERMINAL_PROMPT=0"
        set "COCKPIT_DIRTY="
        for /f "delims=" %%S in ('git status --porcelain 2^>nul') do set "COCKPIT_DIRTY=1"
        if defined COCKPIT_DIRTY (
            echo   [HINWEIS] Lokale Aenderungen vorhanden - kein automatisches Update.
        ) else (
            git pull --quiet --ff-only >nul 2>&1
        )
    )
)

:: --- 0a. Neues Symbol nach einem Update anzeigen --------------------------
::  Windows merkt sich Symbole in einem eigenen Speicher. Bringt ein Update
::  ein neues app.ico, zeigt das Desktop-Icon sonst weiter das alte Bild.
::  Deshalb: Hat sich app.ico seit dem letzten Start aus diesem Ordner
::  geaendert (oder ist es der erste Start), den Symbol-Speicher einmal
::  auffrischen. Der letzte Stand steht je Ordner in einer kleinen Datei
::  unter LOCALAPPDATA\Ausbildungs-Cockpit - so stoeren sich zwei Kopien
::  auf einem PC nicht. Erst merken, dann auffrischen: Laesst sich die Datei
::  nicht schreiben, wird nicht bei jedem Start neu aufgefrischt. ie4uinit
::  laeuft ohne Warten, Fehler werden still uebergangen - der Start darf
::  daran nie haengen. Der Pfad kommt per Variable: In einem Ordner mit
::  eckigen Klammern im Namen startet PowerShell nicht in diesem Ordner.
::  Nur .NET-Aufrufe statt Cmdlets: das spart das Laden von Modulen.
set "COCKPIT_ICO=%~dp0app.ico"
powershell -NoProfile -Command "try { $ErrorActionPreference = 'Stop'; $ico = $env:COCKPIT_ICO; $sha = [Security.Cryptography.SHA256]::Create(); $h = [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($ico))).Replace('-', ''); $k = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($ico.ToLowerInvariant()))).Replace('-', '').Substring(0, 16); $dir = [IO.Path]::Combine($env:LOCALAPPDATA, 'Ausbildungs-Cockpit'); $memo = [IO.Path]::Combine($dir, 'app-ico-' + $k + '.txt'); $old = ''; if ([IO.File]::Exists($memo)) { $old = [IO.File]::ReadAllText($memo).Trim() }; if ($old -ne $h) { [void][IO.Directory]::CreateDirectory($dir); [IO.File]::WriteAllText($memo, $h); [void][Diagnostics.Process]::Start('ie4uinit.exe', '-show'); '  [OK] Symbol-Speicher von Windows aufgefrischt.' } } catch {}" 2>nul

:: --- 0b. Desktop-Icon beim ersten Start anlegen ---------------------------
::  Nur wenn noch keins existiert - ein bewusst geloeschtes oder angepasstes
::  Icon wird nicht angefasst. Es zeigt auf diesen Starter und NICHT auf
::  dropzone.html: ueber file:// waere das Cockpit kein Secure Context.
powershell -NoProfile -Command "$lnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Ausbildungs-Cockpit.lnk'; if (-not (Test-Path $lnk)) { try { $sc = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk); $sc.TargetPath = (Resolve-Path 'start_cockpit.cmd').Path; $sc.WorkingDirectory = (Get-Location).Path; $sc.IconLocation = (Resolve-Path 'app.ico').Path + ',0'; $sc.Description = 'Ausbildungs-Cockpit starten'; $sc.WindowStyle = 7; $sc.Save(); Write-Output '  [OK] Desktop-Icon angelegt.' } catch { Write-Output '  [HINWEIS] Desktop-Icon konnte nicht angelegt werden.' } }"

:: --- 1. Laeuft BEREITS UNSER Server? -------------------------------------
::  Nicht nur "ist der Port belegt?" pruefen: haelt ihn ein fremder Prozess,
::  wuerde Edge fremden Inhalt unter unserem Origin laden. Deshalb wird gegen
::  die echte URL geprueft.
powershell -NoProfile -Command ^
  "try { $r = Invoke-WebRequest '%PROBE%' -Method Head -TimeoutSec 2 -UseBasicParsing; if ($r.StatusCode -eq 200) { exit 0 } else { exit 1 } } catch { exit 1 }"

if %ERRORLEVEL% EQU 0 (
    echo   [OK] Server laeuft bereits auf Port %PORT%.
    goto :launch
)

:: --- 2. Port belegt? Pruefen, ob Server gerade hochfaehrt ------------------
powershell -NoProfile -Command ^
  "if (Get-NetTCPConnection -LocalPort %PORT% -State Listen -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }"

if %ERRORLEVEL% EQU 0 (
    echo   Port %PORT% ist belegt. Warte kurz, falls Server gerade startet ...
    powershell -NoProfile -Command ^
      "$ok=$false; foreach($i in 1..8){ Start-Sleep -Milliseconds 250; try { $r=Invoke-WebRequest '%PROBE%' -Method Head -TimeoutSec 1 -UseBasicParsing; if($r.StatusCode -eq 200){ $ok=$true; break } } catch {} }; if($ok){exit 0}else{exit 1}"
    if not errorlevel 1 (
        echo   [OK] Server laeuft bereits auf Port %PORT%.
        goto :launch
    )
    echo.
    echo   [ABBRUCH] Port %PORT% ist belegt - aber nicht vom Cockpit-Server.
    echo.
    echo   Der Port gehoert zum Origin. Ein anderer Port haette zur Folge,
    echo   dass alle bisherigen Daten "verschwunden" aussehen.
    echo.
    echo   Belegenden Prozess anzeigen:
    echo     powershell -NoProfile -Command "Get-NetTCPConnection -LocalPort %PORT% -State Listen ^| Select-Object OwningProcess"
    echo.
    pause
    exit /b 1
)

:: --- 3. Python-Server im Hintergrund starten ------------------------------
::  "python --version" statt "where python": Windows liefert ohne installiertes
::  Python einen Platzhalter aus dem Microsoft Store mit, den "where" findet,
::  der aber nichts startet.
python --version >nul 2>&1
if %ERRORLEVEL% NEQ 0 (
    echo   [FEHLER] Python wurde nicht gefunden.
    echo   Python von python.org installieren und dabei
    echo   "Add python.exe to PATH" anhaken.
    pause
    exit /b 1
)

echo   Starte lokalen Server auf 127.0.0.1:%PORT% ...
start "" /b powershell -NoProfile -WindowStyle Hidden -Command ^
  "Start-Process python -ArgumentList '-m','http.server','%PORT%','-b','127.0.0.1' -WindowStyle Hidden"

:: --- 4. Warten, bis er wirklich antwortet ---------------------------------
::  Ein festes timeout /t 1 ist geraten. Hier wird gewartet, bis der Server
::  tatsaechlich 200 liefert - sonst zeigt Edge beim ersten Start ERR_CONNECTION_REFUSED.
powershell -NoProfile -Command ^
  "$ok=$false; foreach($i in 1..25){ try { $r=Invoke-WebRequest '%PROBE%' -Method Head -TimeoutSec 1 -UseBasicParsing; if($r.StatusCode -eq 200){ $ok=$true; break } } catch {}; Start-Sleep -Milliseconds 200 }; if($ok){exit 0}else{exit 1}"

if %ERRORLEVEL% NEQ 0 (
    echo   [FEHLER] Server antwortet nicht auf %PROBE%.
    pause
    exit /b 1
)
echo   [OK] Server bereit.

:launch
:: --- 5. Browser im App-Modus oeffnen (Fallback-Kette) ----------------------
::  Prueft der Reihe nach auf Edge, Brave oder Chrome (unterstuetzen alle --app).
::  Wird keiner gefunden, oeffnet der Standard-Browser normal.
set "BROWSER="
for /f "usebackq delims=" %%B in (`powershell -NoProfile -Command ^
  "$candidates = @('msedge.exe', 'brave.exe', 'chrome.exe');" ^
  "foreach ($b in $candidates) {" ^
  "  if ((Test-Path ('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\' + $b)) -or " ^
  "      (Test-Path ('HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\' + $b)) -or " ^
  "      (Get-Command $b -ErrorAction SilentlyContinue)) { $b; break }" ^
  "}"`) do set "BROWSER=%%B"

if defined BROWSER (
    echo   [OK] Starte %BROWSER% im App-Modus ...
    start "" "%BROWSER%" --app="%URL%"
) else (
    echo   [HINWEIS] Kein Chromium-Browser fuer App-Modus gefunden. Oeffne Standard-Browser ...
    start "" "%URL%"
)
exit /b 0
