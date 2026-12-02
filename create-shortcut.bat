@echo off
setlocal
chcp 65001 >nul
cd /d "%~dp0" || exit /b 1

set "QUIET=0"
set "USE_BAT=0"
for %%A in (%*) do (
    if /i "%%~A"=="--quiet" set "QUIET=1"
    if /i "%%~A"=="--bat" set "USE_BAT=1"
)

set "ROOT_DIR=%~dp0"
if "%ROOT_DIR:~-1%"=="\" set "ROOT_DIR=%ROOT_DIR:~0,-1%"

set "ICON_SRC=%ROOT_DIR%\webui\assets\icon.ico"
set "ICON_CACHE=%LOCALAPPDATA%\SuperFaye-Launcher"
set "ICON_DST=%ICON_CACHE%\icon.ico"

if exist "%ICON_SRC%" (
    if not exist "%ICON_CACHE%" mkdir "%ICON_CACHE%" >nul 2>&1
    copy /Y "%ICON_SRC%" "%ICON_DST%" >nul 2>&1
)

if not exist "%ICON_DST%" set "ICON_DST=%ICON_SRC%"

set "EXE_PATH=%ROOT_DIR%\superfaye-launcher.exe"
set "BAT_PATH=%ROOT_DIR%\start.bat"

set "SF_ROOT=%ROOT_DIR%"
set "SF_ICON=%ICON_DST%"
set "SF_EXE=%EXE_PATH%"
set "SF_BAT=%BAT_PATH%"
set "SF_USE_BAT=%USE_BAT%"

powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop';" ^
  "$desktop = [Environment]::GetFolderPath('Desktop');" ^
  "if (-not $desktop) { throw '无法定位桌面目录'; }" ^
  "$lnkPath = Join-Path $desktop 'SuperFaye Launcher.lnk';" ^
  "$shell = New-Object -ComObject WScript.Shell;" ^
  "$sc = $shell.CreateShortcut($lnkPath);" ^
  "$q = [char]34;" ^
  "if (($env:SF_USE_BAT -ne '1') -and (Test-Path -LiteralPath $env:SF_EXE)) {" ^
  "  $sc.TargetPath = $env:SF_EXE;" ^
  "  $sc.Arguments = '';" ^
  "} else {" ^
  "  $sc.TargetPath = Join-Path $env:SystemRoot 'System32\cmd.exe';" ^
  "  $sc.Arguments = '/c ' + $q + $q + $env:SF_BAT + $q + $q;" ^
  "}" ^
  "$sc.WorkingDirectory = $env:SF_ROOT;" ^
  "if (Test-Path -LiteralPath $env:SF_ICON) { $sc.IconLocation = $env:SF_ICON + ',0'; }" ^
  "$sc.Description = 'SuperFaye Launcher - 游戏启动器、插件管理与键鼠宏自动化工作台';" ^
  "$sc.Save();" ^
  "Write-Host ('[完成] 已创建桌面快捷方式: ' + $lnkPath);" ^
  "if (Test-Path -LiteralPath $env:SF_ICON) { Write-Host ('[图标] ' + $env:SF_ICON); }"
if errorlevel 1 (
    echo [错误] 创建桌面快捷方式失败。
    if "%QUIET%"=="0" pause
    exit /b 1
)

if "%QUIET%"=="0" pause
exit /b 0
