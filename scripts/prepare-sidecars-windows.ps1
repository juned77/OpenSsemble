$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Out = Join-Path $Root "src-tauri\resources\bin"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Get-ChildItem -Path $Out -Exclude ".gitkeep" | Remove-Item -Force -Recurse
New-Item -ItemType File -Force -Path (Join-Path $Out ".gitkeep") | Out-Null

$Tmp = Join-Path $env:TEMP "openssemble_sidecars_win"
if (Test-Path $Tmp) { Remove-Item $Tmp -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null

Write-Host "Staging Windows x64 sidecars into $Out..."

# 1. FFmpeg & FFprobe (gyan.dev essentials)
$FfmpegZip = Join-Path $Tmp "ffmpeg.zip"
Invoke-WebRequest -Uri "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip" -OutFile $FfmpegZip
Expand-Archive -Path $FfmpegZip -DestinationPath (Join-Path $Tmp "ffmpeg") -Force
Get-ChildItem -Path (Join-Path $Tmp "ffmpeg") -Recurse -Include "ffmpeg.exe", "ffprobe.exe" | ForEach-Object {
  Copy-Item $_.FullName -Destination $Out -Force
  Write-Host "  + $($_.Name)"
}

# 2. whisper.cpp Windows x64 prebuilt binaries
$WhisperZip = Join-Path $Tmp "whisper.zip"
$WhisperUrl = "https://github.com/ggml-org/whisper.cpp/releases/latest/download/whisper-bin-x64.zip"
try {
  Invoke-WebRequest -Uri $WhisperUrl -OutFile $WhisperZip
  Expand-Archive -Path $WhisperZip -DestinationPath (Join-Path $Tmp "whisper") -Force
  Get-ChildItem -Path (Join-Path $Tmp "whisper") -Recurse -Include "whisper-cli.exe", "*.dll" | ForEach-Object {
    Copy-Item $_.FullName -Destination $Out -Force
  }
  Write-Host "  + whisper-cli.exe + DLLs"
} catch {
  Write-Warning "Could not download whisper-bin-x64.zip automatically: $_"
}

# 3. Standalone yt-dlp.exe
Invoke-WebRequest -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile (Join-Path $Out "yt-dlp.exe")
Write-Host "  + yt-dlp.exe"

# 4. Standalone deno.exe (JS runtime for YouTube challenge solving)
$DenoZip = Join-Path $Tmp "deno.zip"
Invoke-WebRequest -Uri "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip" -OutFile $DenoZip
Expand-Archive -Path $DenoZip -DestinationPath (Join-Path $Tmp "deno") -Force
Copy-Item (Join-Path $Tmp "deno\deno.exe") -Destination $Out -Force
Write-Host "  + deno.exe"

Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "Done! Windows sidecars staged:"
Get-ChildItem $Out | Format-Table Name, Length
