$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root "dist"
$portableDir = Join-Path $dist "PS2OPLServer-Portable"
$exeSrc = Join-Path $root "target\release\PS2OPLServer.exe"

if (-not (Test-Path $exeSrc)) {
    throw "No se encontró $exeSrc. Ejecutá primero: cargo build --release -p ps2opl-gui"
}

if (Test-Path $portableDir) {
    Remove-Item $portableDir -Recurse -Force
}
New-Item -ItemType Directory -Path $portableDir -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $portableDir "docs") -Force | Out-Null

Copy-Item $exeSrc (Join-Path $portableDir "PS2OPLServer.exe")
Copy-Item $exeSrc (Join-Path $dist "PS2OPLServer.exe")
Copy-Item (Join-Path $root "README.md") (Join-Path $portableDir "README.md")
Copy-Item (Join-Path $root "docs\*") (Join-Path $portableDir "docs") -Recurse
Set-Content -Path (Join-Path $portableDir "portable.flag") -Value "Portable mode enabled: config.toml and logs/ are stored alongside PS2OPLServer.exe"

$zipPath = Join-Path $dist "PS2OPLServer-Portable.zip"
if (Test-Path $zipPath) {
    Remove-Item $zipPath -Force
}
Compress-Archive -Path (Join-Path $portableDir "*") -DestinationPath $zipPath -CompressionLevel Optimal

Write-Output "Empaquetado completado:"
Write-Output "  - Ejecutable: $(Join-Path $dist 'PS2OPLServer.exe')"
Write-Output "  - Portable:   $zipPath"

# Si Inno Setup (iscc) está instalado, compilar también el instalador Windows
$iscc = Get-Command iscc -ErrorAction SilentlyContinue
if ($iscc) {
    & $iscc.Source (Join-Path $root "installer\PS2OPLServer.iss")
    Write-Output "  - Instalador compilado en $dist"
} else {
    Write-Output "  - Script de instalador listo en installer\PS2OPLServer.iss (instalá Inno Setup para compilar el .exe instalador)"
}
