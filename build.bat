@echo off
setlocal EnableDelayedExpansion
chcp 65001 >nul
cd /d "%~dp0" || exit /b 1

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

set "MISSING_TOOL=0"
where cargo.exe >nul 2>&1 || set "MISSING_TOOL=1"
where gcc.exe >nul 2>&1 || set "MISSING_TOOL=1"
where windres.exe >nul 2>&1 || set "MISSING_TOOL=1"

if "%MISSING_TOOL%"=="1" (
    echo [错误] 缺少源码编译工具链（需要 Rust Cargo 与 MinGW-w64 UCRT64 的 gcc/windres）。
    echo [提示] 普通用户无需自行编译，可直接从 GitHub Releases 下载预编译版，或运行 start.bat 自动获取。
    echo [提示] 如需从源码编译，请运行 setup-env.bat 自动配置环境。
    exit /b 1
)

echo [构建] 正在编译 SuperFaye Launcher Release 版本...
cargo build --locked --release
if errorlevel 1 (
    echo [错误] 编译失败。
    exit /b 1
)

powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop';" ^
  "$t = ((cargo metadata --no-deps --format-version 1) -join '' | ConvertFrom-Json).target_directory;" ^
  "$rel = Join-Path $t 'release';" ^
  "$exeSrc = Join-Path $rel 'superfaye-launcher.exe';" ^
  "$exeDst = '.\superfaye-launcher.exe';" ^
  "Copy-Item -LiteralPath $exeSrc -Destination $exeDst -Force;" ^
  "$loader = Join-Path $rel 'WebView2Loader.dll';" ^
  "if (-not (Test-Path -LiteralPath $loader)) {" ^
  "  $cand = Get-ChildItem -Path (Join-Path $rel 'build') -Filter 'WebView2Loader.dll' -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match 'webview2-com-sys.*[\\/]out[\\/]x64[\\/]' } | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1;" ^
  "  if ($cand) { $loader = $cand.FullName }" ^
  "}" ^
  "if (-not (Test-Path -LiteralPath $loader)) { throw '未找到 WebView2Loader.dll 编译产物'; }" ^
  "$installed = Join-Path (Get-Location) 'WebView2Loader.dll';" ^
  "if ((-not (Test-Path -LiteralPath $installed)) -or ([Convert]::ToBase64String([IO.File]::ReadAllBytes($loader)) -cne [Convert]::ToBase64String([IO.File]::ReadAllBytes($installed)))) {" ^
  "  Copy-Item -LiteralPath $loader -Destination $installed -Force" ^
  "}" ^
  "(Get-Item -LiteralPath $exeDst).LastWriteTimeUtc = [DateTime]::UtcNow"
if errorlevel 1 (
    echo [错误] 复制产物失败。
    exit /b 1
)

echo [完成] 已输出 superfaye-launcher.exe 与 WebView2Loader.dll
