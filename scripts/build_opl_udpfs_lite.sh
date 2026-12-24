#!/usr/bin/env bash
set -euo pipefail

export PS2DEV=/usr/local/ps2dev
export PS2SDK=$PS2DEV/ps2sdk
export GSKIT=$PS2DEV/gsKit
export PATH="$PATH:$PS2DEV/bin:$PS2DEV/ee/bin:$PS2DEV/iop/bin:$PS2DEV/dvp/bin:$PS2SDK/bin"

cd /root/opl-build

# Patch silent fallback to native OPL UDPFS core (udpfs_cdvdman + udpfs_fhi + udpfs_mcemu)
# when external neutrino.elf is not present, avoiding the 6-second warning popup.
python3 - <<'PY'
p = "src/udpfssupport.c"
s = open(p, "r", encoding="utf-8").read()
old = """        } else if (neutrinoPath == NULL) {
            guiWarning(_l(_STR_NEUTRINO_NOT_FOUND), 6);
            coreLoader = 0;"""
new = """        } else if (neutrinoPath == NULL) {
            coreLoader = 0;"""
if old in s:
    open(p, "w", encoding="utf-8").write(s.replace(old, new, 1))
    print("Patched silent OPL-core fallback in src/udpfssupport.c")
elif new in s:
    print("Already patched src/udpfssupport.c")
else:
    print("WARNING: pattern not found in src/udpfssupport.c")
PY

# Clean EE frontend objects so RIPTOPLITE=udpfs macros recompile cleanly (keeps prebuilt IRX modules)
rm -rf obj/ asm/lite_irx_stubs.c RIPTOPL*.ELF

# Build dedicated Plug & Play UDPFS-only OPL ELF (stop before Makefile's ps2-packer step)
make -j"$(nproc)" RIPTOPLITE=udpfs opl_stripped.elf

ELF_IN="opl_stripped.elf"
echo "Built unpacked ELF: $ELF_IN ($(stat -c%s "$ELF_IN") bytes)"

# Pack with ps2-packer (LZMA) into Windows dist/
OUT_WIN="/mnt/c/Users/Tom/Desktop/DEVS/PS2OPLRUST/dist/OPNPS2LD-PS2OPLServer.ELF"
mkdir -p "$(dirname "$OUT_WIN")"

cd /usr/local/ps2dev/share
ln -sf /usr/local/ps2dev/share/ps2-packer/module/lzma-packer.so ./lzma-packer.so
/usr/local/ps2dev/bin/ps2-packer -p lzma -s ps2-packer/stub/lzma-1d00-stub "/root/opl-build/$ELF_IN" "$OUT_WIN"

ls -lh "$OUT_WIN"
sha256sum "$OUT_WIN"
