#!/usr/bin/env bash
set -euo pipefail

echo "=== [1/3] Checking / installing ps2dev v2.0.0 ==="
if [ ! -x /usr/local/ps2dev/ee/bin/mips64r5900el-ps2-elf-gcc ]; then
  mkdir -p /usr/local/ps2dev
  echo "Downloading ps2dev-ubuntu-latest.tar.gz (v2.0.0)..."
  curl -fL --retry 3 -o /tmp/ps2dev.tar.gz \
    https://github.com/ps2dev/ps2dev/releases/download/v2.0.0/ps2dev-ubuntu-latest.tar.gz
  echo "Extracting to /usr/local/ps2dev..."
  tar -xzf /tmp/ps2dev.tar.gz -C /usr/local
  rm -f /tmp/ps2dev.tar.gz
fi

export PS2DEV=/usr/local/ps2dev
export PS2SDK="$PS2DEV/ps2sdk"
export GSKIT="$PS2DEV/gsKit"
export PATH="$PATH:$PS2DEV/bin:$PS2DEV/ee/bin:$PS2DEV/iop/bin:$PS2DEV/dvp/bin:$PS2SDK/bin"

echo "Toolchain ready:"
mips64r5900el-ps2-elf-gcc --version | head -n 1
ls -la "$PS2DEV" | head -n 12
