$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Out = Join-Path $Root "src-tauri\resources\bin"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Get-ChildItem -Path $Out -Exclude ".gitkeep" | Remove-Item -Force -Recurse
New-Item -ItemType File -Force -Path (Join-Path $Out ".gitkeep") | Out-Null

$Tmp = Join-Path $env:TEMP "openssemble_sidecars_win"
if (Test-Path $Tmp) { Remove-Item $Tmp -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null

$Headers = @{ "User-Agent" = "OpenSsemble-Release" }

function Assert-Sidecar([string]$Name) {
  $Path = Join-Path $Out $Name
  if (-not (Test-Path $Path)) {
    throw "Missing required sidecar binary: $Name"
  }
  $Item = Get-Item $Path
  if ($Item.Length -lt 1024) {
    throw "Sidecar $Name is too small ($($Item.Length) bytes)"
  }
  Write-Host ("  + {0} ({1:N1} MB)" -f $Name, ($Item.Length / 1MB))
}

Write-Host "Staging Windows x64 sidecars into $Out..."

# 1. FFmpeg & FFprobe (BtbN / FFmpeg-Builds win64 GPL)
$FfmpegZip = Join-Path $Tmp "ffmpeg.zip"
$FfmpegUrl = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
Write-Host "Downloading FFmpeg from $FfmpegUrl"
Invoke-WebRequest -Uri $FfmpegUrl -OutFile $FfmpegZip -Headers $Headers
Expand-Archive -Path $FfmpegZip -DestinationPath (Join-Path $Tmp "ffmpeg") -Force
Get-ChildItem -Path (Join-Path $Tmp "ffmpeg") -Recurse -Include "ffmpeg.exe", "ffprobe.exe" | ForEach-Object {
  Copy-Item $_.FullName -Destination $Out -Force
}

# 2. whisper.cpp Windows x64 prebuilt binaries.
# Official "latest" tags (v1.9.x) are source-only, so pick the newest b* asset.
$WhisperZip = Join-Path $Tmp "whisper.zip"
$WhisperUrl = $null
try {
  $Releases = Invoke-RestMethod -Uri "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=40" -Headers $Headers
  foreach ($Release in $Releases) {
    if ($Release.tag_name -like "b*") {
      $Asset = $Release.assets | Where-Object { $_.name -eq "whisper-bin-x64.zip" } | Select-Object -First 1
      if ($Asset) {
        $WhisperUrl = $Asset.browser_download_url
        Write-Host "Using whisper.cpp $($Release.tag_name) -> $WhisperUrl"
        break
      }
    }
  }
} catch {
  Write-Warning "GitHub release lookup for whisper.cpp failed: $_"
}
if (-not $WhisperUrl) {
  $WhisperUrl = "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip"
  Write-Host "Falling back to $WhisperUrl"
}
Invoke-WebRequest -Uri $WhisperUrl -OutFile $WhisperZip -Headers $Headers
Expand-Archive -Path $WhisperZip -DestinationPath (Join-Path $Tmp "whisper") -Force
Get-ChildItem -Path (Join-Path $Tmp "whisper") -Recurse -Include "whisper-cli.exe", "*.dll" | ForEach-Object {
  Copy-Item $_.FullName -Destination $Out -Force
}

# 3. Standalone yt-dlp.exe
Invoke-WebRequest -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile (Join-Path $Out "yt-dlp.exe") -Headers $Headers

# 4. Standalone deno.exe (JS runtime for YouTube challenge solving)
$DenoZip = Join-Path $Tmp "deno.zip"
Invoke-WebRequest -Uri "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip" -OutFile $DenoZip -Headers $Headers
Expand-Archive -Path $DenoZip -DestinationPath (Join-Path $Tmp "deno") -Force
Copy-Item (Join-Path $Tmp "deno\deno.exe") -Destination $Out -Force

Assert-Sidecar "ffmpeg.exe"
Assert-Sidecar "ffprobe.exe"
Assert-Sidecar "whisper-cli.exe"
Assert-Sidecar "yt-dlp.exe"
Assert-Sidecar "deno.exe"

Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "Done! Windows sidecars staged:"
Get-ChildItem $Out | Format-Table Name, Length
