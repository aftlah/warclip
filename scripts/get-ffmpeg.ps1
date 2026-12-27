# Mengunduh ffmpeg.exe ke src-tauri\bin supaya ikut masuk ke installer.
# Dijalankan otomatis oleh "npm run build" (lewat prebuild). Aman dijalankan berulang.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$bin  = Join-Path $root 'src-tauri\bin'
$dest = Join-Path $bin 'ffmpeg.exe'

if (Test-Path $dest) {
    Write-Host "ffmpeg.exe sudah ada: $dest"
    exit 0
}

New-Item -ItemType Directory -Force -Path $bin | Out-Null
$tmp = Join-Path $env:TEMP ("warclip_ffmpeg_" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$zip = Join-Path $tmp 'ffmpeg.zip'

# Build "essentials" (sudah ada NVENC, AMF, QSV, ddagrab). Cadangan: build BtbN dari GitHub.
$urls = @(
    'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip',
    'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip'
)

$ok = $false
foreach ($u in $urls) {
    try {
        Write-Host "Mengunduh ffmpeg dari $u ..."
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -Uri $u -OutFile $zip -UseBasicParsing
        $ok = $true
        break
    } catch {
        Write-Host "Gagal: $($_.Exception.Message)"
    }
}
if (-not $ok) { throw 'Tidak bisa mengunduh ffmpeg. Taruh ffmpeg.exe manual di src-tauri\bin\ffmpeg.exe' }

Expand-Archive -Path $zip -DestinationPath $tmp -Force
$found = Get-ChildItem -Path $tmp -Recurse -Filter 'ffmpeg.exe' | Select-Object -First 1
if (-not $found) { throw 'ffmpeg.exe tidak ada di dalam arsip' }
Copy-Item $found.FullName $dest -Force
Remove-Item -Recurse -Force $tmp

& $dest -hide_banner -version | Select-Object -First 1
Write-Host "Siap: $dest"
