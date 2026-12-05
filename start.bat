@echo off
setlocal EnableDelayedExpansion
chcp 65001 >nul
cd /d "%~dp0" || exit /b 1

set "SMOKE_CHECK=0"
set "FORCE_BUILD=0"
for %%A in (%*) do (
    if /i "%%~A"=="--check" set "SMOKE_CHECK=1"
    if /i "%%~A"=="--build" set "FORCE_BUILD=1"
)

call :probe_toolchain

set "HAS_BIN=0"
if exist "%~dp0superfaye-launcher.exe" if exist "%~dp0WebView2Loader.dll" set "HAS_BIN=1"

if "%FORCE_BUILD%"=="1" (
    if "%HAS_TOOLCHAIN%"=="0" (
        echo [提示] 未检测到完整编译环境，正在启动 setup-env.bat...
        call "%~dp0setup-env.bat" || exit /b 1
        call :probe_toolchain
    )
    call "%~dp0build.bat" || exit /b 1
    goto after_bin_ready
)

if "%HAS_BIN%"=="1" (
    if "%HAS_TOOLCHAIN%"=="1" (
        set "MACRO_CHECK_ROOT=%~dp0"
        powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
          "$root = $env:MACRO_CHECK_ROOT.TrimEnd('\');" ^
          "$exe = Join-Path $root 'superfaye-launcher.exe';" ^
          "$t = (Get-Item -LiteralPath $exe).LastWriteTime;" ^
          "$watch = @();" ^
          "foreach ($d in @('src','webui','assets')) { $p = Join-Path $root $d; if (Test-Path -LiteralPath $p) { $watch += Get-ChildItem -LiteralPath $p -Recurse -File -ErrorAction SilentlyContinue } };" ^
          "$watch += Get-ChildItem -LiteralPath $root -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -in @('Cargo.toml','Cargo.lock','build.rs','build.bat','rust-toolchain.toml') };" ^
          "if ($watch | Where-Object { $_.FullName -notmatch '\\webui\\vendor\\' -and $_.LastWriteTime -gt $t } | Select-Object -First 1) { exit 1 };" ^
          "exit 0"
        if errorlevel 1 (
            call "%~dp0build.bat" || exit /b 1
        )
    )
    goto after_bin_ready
)

if "%HAS_TOOLCHAIN%"=="1" (
    call "%~dp0build.bat" || exit /b 1
    goto after_bin_ready
)

if "%SMOKE_CHECK%"=="1" if not "%MACRO_AUTO_FETCH%"=="1" (
    echo [错误] 当前目录缺少 superfaye-launcher.exe 或 WebView2Loader.dll，且未安装 Rust/MinGW 编译环境。
    echo [提示] 可从 GitHub Releases 下载预编译包，或先运行 setup-env.bat 安装编译环境。
    exit /b 1
)

echo [提示] 当前目录缺少预编译程序（superfaye-launcher.exe / WebView2Loader.dll），且本机未安装 Rust / MinGW 编译环境。
echo.
echo   [1] 从 GitHub Releases 自动下载预编译程序（推荐，免装环境直接运行）
echo   [2] 自动安装 Rust + MinGW 编译环境并从源码构建
echo   [3] 退出
echo.
set "CHOICE="
set /p "CHOICE=请选择 [1/2/3]（直接回车默认选 1）: "
if "%CHOICE%"=="" set "CHOICE=1"

if "%CHOICE%"=="1" (
    call :fetch_release_binaries || exit /b 1
    goto after_bin_ready
)
if "%CHOICE%"=="2" (
    call "%~dp0setup-env.bat" || exit /b 1
    call "%~dp0build.bat" || exit /b 1
    goto after_bin_ready
)
exit /b 1

:after_bin_ready
call :check_webview2
if "%HAS_WEBVIEW2%"=="0" (
    if "%SMOKE_CHECK%"=="1" (
        echo [警告] 未检测到 Microsoft Edge WebView2 Runtime，桌面窗口可能无法打开。
    ) else (
        echo [提示] 未检测到 Microsoft Edge WebView2 Runtime（运行桌面界面必需）。
        set "WV_ANS="
        set /p "WV_ANS=是否立即自动安装 WebView2 Runtime？[Y/n]: "
        if /i not "!WV_ANS!"=="n" (
            call "%~dp0setup-env.bat"
        )
    )
)

rem Launch the original executable beside its WebView2 loader instead of staging an elevated program in TEMP.
set "MACRO_EXE=%~dp0superfaye-launcher.exe"
if defined LOCALAPPDATA if exist "%~dp0webui\assets\icon.ico" (
    if not exist "%LOCALAPPDATA%\SuperFaye-Launcher" mkdir "%LOCALAPPDATA%\SuperFaye-Launcher" >nul 2>&1
    fc /b "%~dp0webui\assets\icon.ico" "%LOCALAPPDATA%\SuperFaye-Launcher\icon.ico" >nul 2>&1 || copy /Y "%~dp0webui\assets\icon.ico" "%LOCALAPPDATA%\SuperFaye-Launcher\icon.ico" >nul
)

set "MACRO_PROJECT_ROOT=%~dp0"
if "%SMOKE_CHECK%"=="1" (
    powershell.exe -NoProfile -NonInteractive -Command "$p = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()); $run = @{ FilePath=$env:MACRO_EXE; WorkingDirectory=$env:MACRO_PROJECT_ROOT; ArgumentList='--smoke-health'; Wait=$true; PassThru=$true; ErrorAction='Stop' }; if ($p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { $run.NoNewWindow=$true } else { $run.Verb='RunAs' }; $app = Start-Process @run; exit $app.ExitCode"
    exit /b !errorlevel!
)

echo [启动] 正在打开 SuperFaye Launcher (Rust)...
start "" /d "%~dp0" "%MACRO_EXE%" %*
exit /b !errorlevel!

:probe_toolchain
set "HAS_TOOLCHAIN=0"
set "PROBE_PATH=%PATH%"
if exist "%USERPROFILE%\.cargo\bin" set "PROBE_PATH=%USERPROFILE%\.cargo\bin;%PROBE_PATH%"
if defined CARGO_HOME if exist "%CARGO_HOME%\bin" set "PROBE_PATH=%CARGO_HOME%\bin;%PROBE_PATH%"
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin") do (
    if exist "%%~fD\gcc.exe" set "PROBE_PATH=%%~fD;%PROBE_PATH%"
)
for /d %%D in ("%USERPROFILE%\scoop\apps\mingw*\current\bin") do (
    if exist "%%~fD\gcc.exe" set "PROBE_PATH=%%~fD;%PROBE_PATH%"
)
for %%D in ("C:\msys64\ucrt64\bin" "C:\msys64\mingw64\bin" "C:\mingw64\bin" "C:\WinLibs\mingw64\bin") do (
    if exist "%%~D\gcc.exe" set "PROBE_PATH=%%~D;%PROBE_PATH%"
)
setlocal
set "PATH=%PROBE_PATH%"
where cargo.exe >nul 2>&1 || (endlocal & exit /b 0)
where gcc.exe >nul 2>&1 || (endlocal & exit /b 0)
where windres.exe >nul 2>&1 || (endlocal & exit /b 0)
endlocal & set "HAS_TOOLCHAIN=1"
exit /b 0

:check_webview2
set "HAS_WEBVIEW2=0"
for %%K in (
    "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    "HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    "HKCU\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
) do (
    for /f "tokens=2,*" %%A in ('reg query %%K /v pv 2^>nul ^| findstr /i "pv"') do (
        if not "%%B"=="" if not "%%B"=="0.0.0.0" set "HAS_WEBVIEW2=1"
    )
)
exit /b 0

:fetch_release_binaries
echo [下载] 正在从 GitHub Releases 下载预编译程序...
set "SF_DL_ROOT=%~dp0"
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop';" ^
  "$ProgressPreference = 'SilentlyContinue';" ^
  "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "$root = $env:SF_DL_ROOT.TrimEnd('\');" ^
  "$zip = Join-Path $env:TEMP 'SuperFaye-Macro-win64.zip';" ^
  "$stage = Join-Path $env:TEMP 'SuperFaye-Macro-stage';" ^
  "$url = 'https://github.com/YSER14/SuperFaye-Macro/releases/latest/download/SuperFaye-Macro-win64.zip';" ^
  "if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force };" ^
  "Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing;" ^
  "Expand-Archive -LiteralPath $zip -DestinationPath $stage -Force;" ^
  "$exe = Get-ChildItem -Path $stage -Filter 'superfaye-launcher.exe' -Recurse | Select-Object -First 1;" ^
  "$dll = Get-ChildItem -Path $stage -Filter 'WebView2Loader.dll' -Recurse | Select-Object -First 1;" ^
  "if (-not $exe -or -not $dll) { throw '下载的压缩包缺少必要运行文件' };" ^
  "Copy-Item -LiteralPath $exe.FullName -Destination (Join-Path $root 'superfaye-launcher.exe') -Force;" ^
  "Copy-Item -LiteralPath $dll.FullName -Destination (Join-Path $root 'WebView2Loader.dll') -Force;" ^
  "Remove-Item -LiteralPath $zip, $stage -Recurse -Force -ErrorAction SilentlyContinue"
if errorlevel 1 (
    echo [错误] 自动下载失败。请检查网络连接，或手动前往以下页面下载解压后使用：
    echo        https://github.com/YSER14/SuperFaye-Macro/releases
    exit /b 1
)
echo [完成] 已下载并配置好 superfaye-launcher.exe 与 WebView2Loader.dll
exit /b 0
