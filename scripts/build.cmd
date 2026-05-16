@echo off
setlocal
cd /d "%~dp0.."

REM MSVC + LLVM for Rust on Windows (same as start.cmd).
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VSINSTALL="
if exist "%VSWHERE%" (
  for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Workload.VCTools -property installationPath 2^>nul`) do set "VSINSTALL=%%i"
)
if not defined VSINSTALL if exist "%VSWHERE%" (
  for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -property installationPath 2^>nul`) do set "VSINSTALL=%%i"
)
if defined VSINSTALL if exist "%VSINSTALL%\VC\Auxiliary\Build\vcvarsall.bat" (
  if /i "%PROCESSOR_ARCHITECTURE%"=="ARM64" (
    call "%VSINSTALL%\VC\Auxiliary\Build\vcvarsall.bat" arm64
  ) else (
    call "%VSINSTALL%\VC\Auxiliary\Build\vcvarsall.bat" x64
  )
  if exist "%VSINSTALL%\VC\Tools\Llvm\ARM64\bin\clang.exe" set "PATH=%VSINSTALL%\VC\Tools\Llvm\ARM64\bin;%PATH%"
  if exist "%VSINSTALL%\VC\Tools\Llvm\x64\bin\clang.exe" set "PATH=%VSINSTALL%\VC\Tools\Llvm\x64\bin;%PATH%"
  if exist "%VSINSTALL%\VC\Tools\Llvm\bin\clang.exe" set "PATH=%VSINSTALL%\VC\Tools\Llvm\bin;%PATH%"
)

where clang >nul 2>&1
if errorlevel 1 (
  if exist "%ProgramFiles%\LLVM\bin\clang.exe" set "PATH=%ProgramFiles%\LLVM\bin;%PATH%"
)

if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\lumen\cargo-target"
if not defined CARGO_BUILD_JOBS set "CARGO_BUILD_JOBS=1"

node "%~dp0with-cargo-env.mjs" pnpm exec turbo build %*
exit /b %ERRORLEVEL%
