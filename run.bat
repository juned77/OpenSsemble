@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

if "%HOST%"=="" set "HOST=127.0.0.1"
if "%PORT%"=="" set "PORT=8765"

echo Starting OpenSsemble on http://%HOST%:%PORT%

where uv >nul 2>nul
if %ERRORLEVEL%==0 (
  if not exist ".venv" (
    uv sync
    if errorlevel 1 exit /b 1
  )
  uv run uvicorn backend.main:app --host %HOST% --port %PORT%
  exit /b %ERRORLEVEL%
)

where python >nul 2>nul
if %ERRORLEVEL%==0 (
  set "PY=python"
) else (
  set "PY=py"
)

if not exist ".venv" (
  %PY% -m venv .venv
  if errorlevel 1 exit /b 1
  .venv\Scripts\python -m pip install --upgrade pip
  .venv\Scripts\pip install -r requirements.txt
  if errorlevel 1 exit /b 1
)

.venv\Scripts\uvicorn backend.main:app --host %HOST% --port %PORT%
