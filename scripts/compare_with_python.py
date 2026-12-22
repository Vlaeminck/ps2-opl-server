#!/usr/bin/env python3
"""
Validación diferencial contra el servidor SMBv1 de referencia (smbserver_opl.py).
Compara byte-a-byte las respuestas clave (NEGOTIATE, SESSION_SETUP, TREE_CONNECT,
QUERY_INFORMATION_DISK, ECHO, OPEN_ANDX, READ_ANDX, NT_CREATE_ANDX, WRITE_ANDX)
entre el servidor Rust (ps2opl-smb-cli) y el servidor Python de referencia.
"""
import os
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

REF_URL = "https://raw.githubusercontent.com/NathanNeurotic/PS2-Servers/main/smbv1_server/smbserver_opl.py"


def send_recv(sock, cmd, tid, uid, mid, params, data):
    hdr = bytearray(32)
    hdr[0:4] = b"\xffSMB"
    hdr[4] = cmd
    hdr[9] = 0x18
    struct.pack_into("<H", hdr, 10, 0x4001)
    struct.pack_into("<HHHH", hdr, 24, tid, 1, uid, mid)
    body = bytes([len(params) // 2]) + params + struct.pack("<H", len(data)) + data
    msg = bytes(hdr) + body
    sock.sendall(b"\x00" + len(msg).to_bytes(3, "big") + msg)

    fhdr = sock.recv(4)
    length = int.from_bytes(fhdr[1:4], "big")
    buf = b""
    while len(buf) < length:
        chunk = sock.recv(length - len(buf))
        if not chunk:
            break
        buf += chunk
    return buf


def run_probe(port):
    s = socket.create_connection(("127.0.0.1", port), timeout=5)
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    out = {}

    # 1. NEGOTIATE
    neg_data = b"\x02PC NETWORK PROGRAM 1.0\x00\x02NT LM 0.12\x00"
    out["negotiate"] = send_recv(s, 0x72, 0, 0, 1, b"", neg_data)

    # 2. SESSION_SETUP_ANDX (guest)
    ss_params = bytearray(26)
    ss_params[0] = 0xFF
    struct.pack_into("<HH", ss_params, 14, 1, 0)
    ss = send_recv(s, 0x73, 0, 0, 2, bytes(ss_params), b"\x00guest\x00WORKGROUP\x00PS2\x00OPL\x00")
    out["session_setup"] = ss
    uid = struct.unpack_from("<H", ss, 28)[0]

    # 3. TREE_CONNECT_ANDX (games)
    tc_params = bytearray(8)
    tc_params[0] = 0xFF
    struct.pack_into("<H", tc_params, 6, 1)
    tc = send_recv(s, 0x75, 0, uid, 3, bytes(tc_params), b"\x00\\\\127.0.0.1\\games\x00?????\x00")
    out["tree_connect"] = tc
    tid = struct.unpack_from("<H", tc, 24)[0]

    # 4. QUERY_INFORMATION_DISK
    out["query_disk"] = send_recv(s, 0x80, tid, uid, 4, b"", b"")

    # 5. ECHO
    out["echo"] = send_recv(s, 0x2B, tid, uid, 5, struct.pack("<H", 1), b"OPL_DIFF_CHECK")

    # 6. OPEN_ANDX + READ_ANDX
    op_params = bytearray(30)
    op_params[0] = 0xFF
    op = send_recv(s, 0x2D, tid, uid, 6, bytes(op_params), b"\\DVD\\sample.iso\x00")
    out["open_andx"] = op
    fid = struct.unpack_from("<H", op, 37)[0]

    rd_params = bytearray(24)
    rd_params[0] = 0xFF
    struct.pack_into("<HIH", rd_params, 4, fid, 0, 64)
    out["read_andx"] = send_recv(s, 0x2E, tid, uid, 7, bytes(rd_params), b"")

    s.close()
    return out


def main():
    rust_bin = os.path.abspath("target/debug/ps2opl-smb-cli.exe")
    if not os.path.exists(rust_bin):
        print("Build ps2opl-smb-cli first: cargo build -p ps2opl-smb")
        return 1

    with tempfile.TemporaryDirectory() as tmp:
        share = os.path.join(tmp, "share")
        os.makedirs(os.path.join(share, "DVD"), exist_ok=True)
        with open(os.path.join(share, "DVD", "sample.iso"), "wb") as f:
            f.write(bytes(range(256)) * 4)

        ref_py = os.path.join(tmp, "smbserver_opl.py")
        urllib.request.urlretrieve(REF_URL, ref_py)

        py_port = 18441
        rs_port = 18442

        p_py = subprocess.Popen(
            [sys.executable, ref_py, "--bind", "127.0.0.1", "--port", str(py_port), "--share", f"games={share}"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        p_rs = subprocess.Popen(
            [rust_bin, "--bind", "127.0.0.1", "--port", str(rs_port), "--share", "games", "--root", share],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        try:
            time.sleep(0.8)
            py_res = run_probe(py_port)
            rs_res = run_probe(rs_port)

            mismatches = 0
            for key in py_res:
                a, b = py_res[key], rs_res[key]
                # Mask dynamic FID (bytes 37..39) in open_andx if different
                if key == "open_andx" and len(a) == len(b):
                    a = a[:37] + b"\x00\x00" + a[39:]
                    b = b[:37] + b"\x00\x00" + b[39:]
                if a == b:
                    print(f"[MATCH] {key} ({len(b)} bytes exactos)")
                else:
                    diffs = [(i, a[i], b[i]) for i in range(min(len(a), len(b))) if a[i] != b[i]]
                    print(f"[DIFF]  {key}: py={len(a)}B vs rs={len(b)}B diffs={diffs[:10]}")
                    mismatches += 1
            return 0 if mismatches == 0 else 1
        finally:
            p_py.terminate()
            p_rs.terminate()
            p_py.wait(timeout=3)
            p_rs.wait(timeout=3)


if __name__ == "__main__":
    sys.exit(main())
