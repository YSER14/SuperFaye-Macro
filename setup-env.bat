@echo off
setlocal EnableDelayedExpansion
chcp 65001 >nul
cd /d "%~dp0" || exit /b 1

set "CHECK_ONLY=0"
if /i "%~1"=="--check" set "CHECK_ONLY=1"

call :refresh_path

echo [环境检查] 正在检查 SuperFaye Launcher 运行与编译环境...
echo.

call :detect_webview2
if "%HAS_WEBVIEW2%"=="1" (
    echo [通过] Microsoft Edge WebView2 Runtime: %WEBVIEW2_VER%
) else (
    echo [缺失] Microsoft Edge WebView2 Runtime（运行桌面界面必需）
)

call :detect_cargo
if "%HAS_CARGO%"=="1" (
    echo [通过] Rust / Cargo: %CARGO_BIN%
) else (
    echo [缺失] Rust / Cargo（仅从源码编译时需要）
)

call :detect_gnu_toolchain
if "%HAS_GNU_TARGET%"=="1" (
    echo [通过] Rust 工具链: stable-x86_64-pc-windows-gnu
) else (
    echo [缺失] Rust 工具链: stable-x86_64-pc-windows-gnu
)

call :detect_mingw
if "%HAS_MINGW%"=="1" (
    echo [通过] MinGW-w64 gcc 与 windres: %MINGW_BIN%
) else (
    echo [缺失] MinGW-w64 UCRT64（gcc / windres，仅从源码编译时需要）
)

echo.

if "%CHECK_ONLY%"=="1" (
    if "%HAS_WEBVIEW2%"=="1" if "%HAS_CARGO%"=="1" if "%HAS_GNU_TARGET%"=="1" if "%HAS_MINGW%"=="1" (
        echo [结果] 所有运行与源码编译依赖均已就绪。
        exit /b 0
    )
    echo [结果] 部分依赖未安装；若仅需直接运行，请下载 Releases 预编译版（仅需 WebView2 Runtime）。
    exit /b 1
)

if "%HAS_WEBVIEW2%"=="0" (
    echo [安装] 正在安装 Microsoft Edge WebView2 Runtime...
    call :install_webview2
    call :detect_webview2
    if "!HAS_WEBVIEW2!"=="0" (
        echo [警告] WebView2 Runtime 自动安装未完成，请手动安装:
        echo        https://developer.microsoft.com/microsoft-edge/webview2/
    )
)

if "%HAS_CARGO%"=="0" (
    echo [安装] 正在安装 Rust（rustup 与 stable-x86_64-pc-windows-gnu）...
    call :install_rust
    call :refresh_path
    call :detect_cargo
)

if "%HAS_CARGO%"=="1" if "%HAS_GNU_TARGET%"=="0" (
    echo [安装] 正在添加 stable-x86_64-pc-windows-gnu 工具链...
    rustup toolchain install stable-x86_64-pc-windows-gnu
    call :detect_gnu_toolchain
)

if "%HAS_MINGW%"=="0" (
    echo [安装] 正在安装 WinLibs MinGW-w64 UCRT64 工具链...
    call :install_mingw
    call :refresh_path
    call :detect_mingw
)

echo.
if "%HAS_CARGO%"=="1" if "%HAS_GNU_TARGET%"=="1" if "%HAS_MINGW%"=="1" (
    echo [完成] 编译环境已就绪，现在可以运行 build.bat 或 start.bat。
    exit /b 0
)

echo [提示] 仍有部分编译依赖未就绪，请检查上方输出或重新打开终端后再试。
exit /b 1

:refresh_path
if exist "%USERPROFILE%\.cargo\bin" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if defined CARGO_HOME if exist "%CARGO_HOME%\bin" set "PATH=%CARGO_HOME%\bin;%PATH%"
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin") do (
    if exist "%%~fD\gcc.exe" set "PATH=%%~fD;%PATH%"
)
for /d %%D in ("%USERPROFILE%\scoop\apps\mingw*\current\bin") do (
    if exist "%%~fD\gcc.exe" set "PATH=%%~fD;%PATH%"
)
for %%D in ("C:\msys64\ucrt64\bin" "C:\msys64\mingw64\bin" "C:\mingw64\bin" "C:\WinLibs\mingw64\bin") do (
    if exist "%%~D\gcc.exe" set "PATH=%%~D;%PATH%"
)
exit /b 0

:detect_webview2
set "HAS_WEBVIEW2=0"
set "WEBVIEW2_VER="
for %%K in (
    "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    "HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    "HKCU\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
) do (
    for /f "tokens=2,*" %%A in ('reg query %%K /v pv 2^>nul ^| findstr /i "pv"') do (
        if not "%%B"=="" if not "%%B"=="0.0.0.0" (
            set "HAS_WEBVIEW2=1"
            set "WEBVIEW2_VER=%%B"
        )
    )
)
exit /b 0

:detect_cargo
set "HAS_CARGO=0"
set "CARGO_BIN="
for /f "delims=" %%P in ('where cargo.exe 2^>nul') do (
    if not defined CARGO_BIN (
        set "HAS_CARGO=1"
        set "CARGO_BIN=%%~fP"
    )
)
exit /b 0

:detect_gnu_toolchain
set "HAS_GNU_TARGET=0"
where rustup.exe >nul 2>&1 || exit /b 0
rustup toolchain list 2>nul | findstr /i "stable-x86_64-pc-windows-gnu" >nul 2>&1
if not errorlevel 1 set "HAS_GNU_TARGET=1"
exit /b 0

:detect_mingw
set "HAS_MINGW=0"
set "MINGW_BIN="
for /f "delims=" %%P in ('where gcc.exe 2^>nul') do (
    if not defined MINGW_BIN (
        if exist "%%~dpPwindres.exe" (
            set "HAS_MINGW=1"
            set "MINGW_BIN=%%~dpP"
        )
    )
)
exit /b 0

:install_webview2
where winget.exe >nul 2>&1
if not errorlevel 1 (
    winget install -e --id Microsoft.EdgeWebView2Runtime --accept-source-agreements --accept-package-agreements
    if not errorlevel 1 exit /b 0
)
echo [下载] 尝试通过微软官方引导程序安装 WebView2 Runtime...
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
  "$ProgressPreference = 'SilentlyContinue';" ^
  "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "$out = Join-Path $env:TEMP 'MicrosoftEdgeWebview2Setup.exe';" ^
  "Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $out -UseBasicParsing;" ^
  "Start-Process -FilePath $out -ArgumentList '/silent','/install' -Wait;" ^
  "Remove-Item -LiteralPath $out -Force -ErrorAction SilentlyContinue"
exit /b %errorlevel%

:install_rust
where winget.exe >nul 2>&1
if not errorlevel 1 (
    winget install -e --id Rustlang.Rustup --accept-source-agreements --accept-package-agreements
    if not errorlevel 1 exit /b 0
)
echo [下载] 尝试通过 rustup-init.exe 安装 Rust...
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
  "$ProgressPreference = 'SilentlyContinue';" ^
  "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "$out = Join-Path $env:TEMP 'rustup-init.exe';" ^
  "Invoke-WebRequest -Uri 'https://win.rustup.rs/x86_64' -OutFile $out -UseBasicParsing;" ^
  "Start-Process -FilePath $out -ArgumentList '-y','--default-toolchain','stable-x86_64-pc-windows-gnu' -Wait;" ^
  "Remove-Item -LiteralPath $out -Force -ErrorAction SilentlyContinue"
exit /b %errorlevel%

:install_mingw
where winget.exe >nul 2>&1
if not errorlevel 1 (
    winget install -e --id BrechtSanders.WinLibs.POSIX.UCRT --accept-source-agreements --accept-package-agreements
    exit /b %errorlevel%
)
echo [错误] 未检测到 winget，无法自动安装 WinLibs MinGW-w64。请手动安装 WinLibs UCRT64 或 MSYS2 ucrt64 后重试。
exit /b 1
