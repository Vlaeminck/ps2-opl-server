#!/usr/bin/env bash
set -euo pipefail

export PS2DEV=/usr/local/ps2dev
export PATH="$PATH:$PS2DEV/bin:$PS2DEV/ee/bin:$PS2DEV/ps2sdk/bin"
export LD_LIBRARY_PATH="/usr/local/ps2dev/share/ps2-packer/module:${LD_LIBRARY_PATH:-}"
OUT_WIN="/mnt/c/Users/Tom/Desktop/DEVS/PS2OPLRUST/dist/OPNPS2LD-PS2OPLServer.ELF"

# ps2-packer resolves ./lzma-packer.so and ps2-packer/stub/lzma-1d00-stub relative to CWD or -s
ln -sf /usr/local/ps2dev/share/ps2-packer/module/lzma-packer.so /usr/local/ps2dev/share/lzma-packer.so
(cd /usr/local/ps2dev/share && ps2-packer /root/opl-build/opl_stripped.elf /root/opl-build/RIPTOPL.ELF)
rm -f /usr/local/ps2dev/share/lzma-packer.so

cp /root/opl-build/RIPTOPL.ELF "$OUT_WIN"
ls -lh "$OUT_WIN"
mips64r5900el-ps2-elf-readelf -h "$OUT_WIN" | head -n 15
sha256sum "$OUT_WIN"
echo "PACK_LZMA_OK"
