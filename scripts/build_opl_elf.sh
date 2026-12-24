#!/usr/bin/env bash
set -euo pipefail

export PS2DEV=/usr/local/ps2dev
export PS2SDK="$PS2DEV/ps2sdk"
export GSKIT="$PS2DEV/gsKit"
export PATH="$PATH:$PS2DEV/bin:$PS2DEV/ee/bin:$PS2DEV/iop/bin:$PS2DEV/dvp/bin:$PS2SDK/bin"

BUILD_DIR="$HOME/opl-build"
WIN_TMP="/mnt/c/Users/Tom/AppData/Local/Temp"
OUT_WIN="/mnt/c/Users/Tom/Desktop/DEVS/PS2OPLRUST/dist/OPNPS2LD-PS2OPLServer.ELF"

echo "=== [1/4] Preparing Open-PS2-Loader (UDPFS C edition) & subrepos offline ==="
if [ ! -f "$BUILD_DIR/Makefile" ]; then
  rm -rf "$BUILD_DIR"
  mkdir -p "$BUILD_DIR"
  tar -xzf "$WIN_TMP/opl-udpfs-src.tar.gz" --strip-components=1 -C "$BUILD_DIR"
fi

rm -rf "$BUILD_DIR/lng_src" "$BUILD_DIR/modules/network/lwNBD"
mkdir -p "$BUILD_DIR/lng_src" "$BUILD_DIR/modules/network/lwNBD"
tar -xzf "$WIN_TMP/opl-lang.tar.gz" --strip-components=1 -C "$BUILD_DIR/lng_src"
tar -xzf "$WIN_TMP/opl-lwnbd.tar.gz" --strip-components=1 -C "$BUILD_DIR/modules/network/lwNBD"

cd "$BUILD_DIR"

# Ensure minimal git metadata so OPL Makefile's OPL_VERSION git commands succeed cleanly
if [ ! -d .git ]; then
  git init -q
  git config user.email "build@ps2oplserver.local"
  git config user.name "PS2OPLServer"
  git add Makefile
  git commit -q -m "build"
fi

# Disable online fetch scripts since subrepos are already extracted offline
printf '#!/bin/sh\nexit 0\n' > tools/download_lng.sh
printf '#!/bin/sh\nexit 0\n' > tools/download_lwNBD.sh
chmod +x tools/download_lng.sh tools/download_lwNBD.sh

echo "=== [2/4] Verifying toolchain ==="
mips64r5900el-ps2-elf-gcc --version | head -n 1

echo "=== [3/4] Generating language headers & compiling RIPTOPL.ELF (OPL 1.2.0 + UDPFS + SMBv1 + ZSO + PADEMU + VMC) ==="
NPROC=$(nproc)
make languages
make -j"$NPROC" LOCALVERSION=-PS2OPLServer RTL=0 IGS=0 PADEMU=1 GSM1080P=1 RIPTOPL.ELF

echo "=== [4/4] Verifying and exporting ELF ==="
ELF_SRC=""
for cand in RIPTOPL.ELF OPNPS2LD.ELF opl.elf; do
  if [ -f "$cand" ]; then
    ELF_SRC="$cand"
    break
  fi
done

if [ -z "$ELF_SRC" ]; then
  echo "ERROR: No output ELF found!"
  ls -la *.ELF *.elf 2>&1 || true
  exit 1
fi

mkdir -p "$(dirname "$OUT_WIN")"
cp "$ELF_SRC" "$OUT_WIN"
ls -lh "$ELF_SRC" "$OUT_WIN"
file "$ELF_SRC" || true
readelf -h "$ELF_SRC" | head -n 15 || true
sha256sum "$OUT_WIN"
echo "BUILD_OPL_ELF_OK"
