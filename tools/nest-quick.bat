@echo off
rem Nest quick run (PLAN T2.11): drag a folder of DXF files (or several DXF files) onto this file.
rem The sheets are written to a new "nest-output" folder next to the input, which opens when done.
rem Keep this file next to nest-cli.exe. Change the settings below as needed;
rem "nest-cli nest --help" lists every option.
setlocal
chcp 65001 >nul

set "SHEET=3000x1500"
set "SPACING=2"
set "EDGE=5"
set "ROTATION=step90"
set "QUALITY=normal"

set "CLI=%~dp0nest-cli.exe"
if not exist "%CLI%" (
  echo nest-cli.exe was not found next to this file: "%CLI%"
  pause
  exit /b 1
)
if "%~1"=="" (
  echo Drag a folder of DXF files onto nest-quick.bat.
  pause
  exit /b 1
)

"%CLI%" nest %* --sheet %SHEET% --spacing %SPACING% --edge-margin %EDGE% --rotation %ROTATION% --quality %QUALITY% --open
set "RC=%ERRORLEVEL%"
echo.
if not "%RC%"=="0" (
  echo Nesting failed: see the messages above.
) else (
  echo Done.
)
pause
exit /b %RC%
