$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root "dist"
$portableDir = Join-Path $dist "PS2OPLServer-Portable"
$exeSrc = Join-Path $root "target\release\PS2OPLServer.exe"
$smbCli = Join-Path $root "target\release\ps2opl-smb-cli.exe"
$udpfsCli = Join-Path $root "target\release\ps2opl-udpfs-cli.exe"
$unifiedCli = Join-Path $root "target\release\ps2opl-cli.exe"
$oplElf = Join-Path $dist "OPNPS2LD-PS2OPLServer.ELF"

if (-not (Test-Path $exeSrc)) {
    throw "No se encontró $exeSrc. Ejecutá primero: cargo build --release -p ps2opl-gui -p ps2opl-smb -p ps2opl-udpfs"
}

if (Test-Path $portableDir) {
    Remove-Item $portableDir -Recurse -Force
}
New-Item -ItemType Directory -Path $portableDir -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $portableDir "docs") -Force | Out-Null

Copy-Item $exeSrc (Join-Path $portableDir "PS2OPLServer.exe")
if (-not (Get-Process PS2OPLServer -ErrorAction SilentlyContinue)) {
    Copy-Item $exeSrc (Join-Path $dist "PS2OPLServer.exe")
} else {
    Write-Output "AVISO: PS2OPLServer.exe está abierto en dist\; no se sobrescribió dist\PS2OPLServer.exe (nuevo binario en target\release\PS2OPLServer.exe y dentro del .zip portable)."
}
if (Test-Path $smbCli) { Copy-Item $smbCli (Join-Path $dist "ps2opl-smb-cli.exe") }
if (Test-Path $udpfsCli) { Copy-Item $udpfsCli (Join-Path $dist "ps2opl-udpfs-cli.exe") }
if (Test-Path $unifiedCli) {
    Copy-Item $unifiedCli (Join-Path $dist "ps2opl-cli.exe")
    Copy-Item $unifiedCli (Join-Path $portableDir "ps2opl-cli.exe")
}
if (Test-Path $oplElf) { Copy-Item $oplElf (Join-Path $portableDir "OPNPS2LD-PS2OPLServer.ELF") }

Copy-Item (Join-Path $root "README.md") (Join-Path $portableDir "README.md")
if (Test-Path (Join-Path $root "LICENSE")) {
    Copy-Item (Join-Path $root "LICENSE") (Join-Path $portableDir "LICENSE")
}
Copy-Item (Join-Path $root "docs\*") (Join-Path $portableDir "docs") -Recurse
Set-Content -Path (Join-Path $portableDir "portable.flag") -Value "Portable mode enabled: config.toml and logs/ are stored alongside PS2OPLServer.exe"

$zipPath = Join-Path $dist "PS2OPLServer-Portable.zip"
if (Test-Path $zipPath) {
    Remove-Item $zipPath -Force
}
Compress-Archive -Path (Join-Path $portableDir "*") -DestinationPath $zipPath -CompressionLevel Optimal

Write-Output "Empaquetado v2.0 completado:"
Get-ChildItem $dist -File | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
