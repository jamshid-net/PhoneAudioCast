@echo off
rem Runs cargo inside the environment of a Visual Studio that really has the
rem x64 C++ libraries. Plain "cargo build" picks the newest Visual Studio, and
rem fails with LNK1104 (msvcrt.lib) if that one lacks the C++ workload.
rem Usage: build.cmd            -> cargo build --release
rem        build.cmd test       -> cargo test
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%ProgramFiles(x86)%\Microsoft Visual Studio\Installer;%PATH%"
set "VCVARS="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if exist "%VSWHERE%" for /f "usebackq delims=" %%I in (`"%VSWHERE%" -all -prerelease -products * -property installationPath`) do call :check "%%I"
if not defined VCVARS (
  echo No Visual Studio with the x64 C++ build tools was found.
  echo Install the "Desktop development with C++" workload.
  exit /b 1
)
call "%VCVARS%" >nul || exit /b 1
cd /d "%~dp0"
if "%~1"=="" (cargo build --release) else (cargo %*)
exit /b %ERRORLEVEL%

:check
if defined VCVARS exit /b 0
for /d %%D in ("%~1\VC\Tools\MSVC\*") do if exist "%%D\lib\x64\msvcrt.lib" set "VCVARS=%~1\VC\Auxiliary\Build\vcvars64.bat"
exit /b 0
