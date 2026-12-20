@echo off
setlocal
cd /d "%~dp0"

if "%HOST%"=="" set "HOST=127.0.0.1"
if "%PORT%"=="" set "PORT=8765"

set "BIN=src-tauri\target\release\openssemble.exe"
if not exist "%BIN%" (
  echo Building OpenSsemble ^(Rust release^)...
  cargo build --release --manifest-path src-tauri\Cargo.toml
  if errorlevel 1 exit /b 1
)

"%BIN%" --host %HOST% --port %PORT% %*
