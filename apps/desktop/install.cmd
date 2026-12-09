@echo off
rem Packages the release build into the installer and runs it.
rem Usage, from apps\desktop:   cargo build --release
rem                             .\install.cmd
setlocal
cd /d "%~dp0"

if not exist "target\release\scriba.exe" (
    echo target\release\scriba.exe not found: run "cargo build --release" first.
    exit /b 1
)

set "NSIS=%ProgramFiles(x86)%\NSIS\makensis.exe"
if not exist "%NSIS%" (
    echo NSIS not found. Install it with:  winget install NSIS.NSIS
    exit /b 1
)

rem version = "x.y.z" from Cargo.toml (the first such line: [package])
set "V="
for /f tokens^=2^ delims^=^" %%a in ('findstr /b /c:"version = " Cargo.toml') do (
    if not defined V set "V=%%a"
)
if not defined V (
    echo Could not read the version from Cargo.toml.
    exit /b 1
)

echo Building the Scriba %V% installer...
"%NSIS%" /V2 /DVERSION=%V% packaging\windows\scriba.nsi || exit /b 1

echo Starting target\release\Scriba-%V%-setup.exe
start "" "target\release\Scriba-%V%-setup.exe"
