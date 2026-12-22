use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ps2opl_smb::protocol::*;
use ps2opl_smb::{Share, SmbServerConfig, SmbServerHandle};

fn temp_share_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ps2opl_test_{}_{}", tag, nanos));
    fs::create_dir_all(dir.join("DVD")).unwrap();
    fs::create_dir_all(dir.join("CD")).unwrap();
    fs::create_dir_all(dir.join("CFG")).unwrap();
    fs::create_dir_all(dir.join("VMC")).unwrap();
    fs::create_dir_all(dir.join("ART")).unwrap();
    dir
}

/// Minimal SMBv1 test client that builds exact OPL/smbman/cdvdman/mcemu wire packets.
struct OplTestClient {
    stream: TcpStream,
    uid: u16,
    tid: u16,
    mid: u16,
}

struct ParsedReply {
    status: u32,
    uid: u16,
    tid: u16,
    word_count: u8,
    params: Vec<u8>,
    data: Vec<u8>,
    raw: Vec<u8>,
}

impl OplTestClient {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_nodelay(true).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Self {
            stream,
            uid: 0,
            tid: 0,
            mid: 1,
        }
    }

    fn send_cmd(&mut self, cmd: u8, params: &[u8], data: &[u8]) -> ParsedReply {
        let mid = self.mid;
        self.mid = self.mid.wrapping_add(1);

        let mut hdr = [0u8; 32];
        hdr[0..4].copy_from_slice(&SMB_MAGIC);
        hdr[4] = cmd;
        hdr[9] = 0x18;
        hdr[10..12].copy_from_slice(&0x4001u16.to_le_bytes());
        hdr[24..26].copy_from_slice(&self.tid.to_le_bytes());
        hdr[26..28].copy_from_slice(&1u16.to_le_bytes());
        hdr[28..30].copy_from_slice(&self.uid.to_le_bytes());
        hdr[30..32].copy_from_slice(&mid.to_le_bytes());

        let mut send_buf = Vec::new();
        send_smb_reply(&mut self.stream, &mut send_buf, &hdr, params, data).unwrap();

        let mut recv_buf = Vec::new();
        let frame = recv_frame(&mut self.stream, &mut recv_buf).unwrap();
        assert_eq!(frame, RecvFrame::Message);
        assert!(recv_buf.len() >= 33);
        assert_eq!(&recv_buf[0..4], &SMB_MAGIC);

        let eclass = recv_buf[5] as u32;
        let ecode = u16::from_le_bytes([recv_buf[7], recv_buf[8]]) as u32;
        let status = eclass | (ecode << 16);
        let tid = u16::from_le_bytes([recv_buf[24], recv_buf[25]]);
        let uid = u16::from_le_bytes([recv_buf[28], recv_buf[29]]);
        let wc = recv_buf[32];
        let p_end = 33 + (wc as usize) * 2;
        let params = recv_buf[33..p_end].to_vec();
        let bc = u16::from_le_bytes([recv_buf[p_end], recv_buf[p_end + 1]]) as usize;
        let data = recv_buf[p_end + 2..p_end + 2 + bc].to_vec();

        ParsedReply {
            status,
            uid,
            tid,
            word_count: wc,
            params,
            data,
            raw: recv_buf,
        }
    }

    fn negotiate(&mut self) -> ParsedReply {
        let mut data = Vec::new();
        data.push(0x02);
        data.extend_from_slice(b"PC NETWORK PROGRAM 1.0\0");
        data.push(0x02);
        data.extend_from_slice(b"NT LM 0.12\0");
        self.send_cmd(SMB_COM_NEGOTIATE, &[], &data)
    }

    fn session_setup_guest(&mut self) -> ParsedReply {
        // WordCount=13 (26 bytes)
        let mut params = vec![0u8; 26];
        params[0] = SMB_COM_NONE;
        params[14..16].copy_from_slice(&1u16.to_le_bytes()); // ansi pw len = 1 (NUL)
        params[16..18].copy_from_slice(&0u16.to_le_bytes()); // uni pw len = 0
        let data = b"\0guest\0WORKGROUP\0PS2\0OPL\0".to_vec();
        let r = self.send_cmd(SMB_COM_SESSION_SETUP_ANDX, &params, &data);
        if r.status == STATUS_SUCCESS {
            self.uid = r.uid;
        }
        r
    }

    fn tree_connect(&mut self, share: &str) -> ParsedReply {
        let mut params = vec![0u8; 8];
        params[0] = SMB_COM_NONE;
        params[6..8].copy_from_slice(&1u16.to_le_bytes()); // PasswordLength = 1
        let mut data = Vec::new();
        data.push(0); // empty share password
        data.extend_from_slice(format!("\\\\192.168.0.2\\{}\0", share).as_bytes());
        data.extend_from_slice(b"?????\0");
        let r = self.send_cmd(SMB_COM_TREE_CONNECT_ANDX, &params, &data);
        if r.status == STATUS_SUCCESS {
            self.tid = r.tid;
        }
        r
    }

    fn open_andx(&mut self, path: &str, access_mode: u16) -> ParsedReply {
        let mut params = vec![0u8; 30];
        params[0] = SMB_COM_NONE;
        params[6..8].copy_from_slice(&access_mode.to_le_bytes());
        let mut data = path.as_bytes().to_vec();
        data.push(0);
        self.send_cmd(SMB_COM_OPEN_ANDX, &params, &data)
    }

    fn nt_create_andx(&mut self, path: &str, disposition: u32, create_options: u32) -> ParsedReply {
        let mut params = vec![0u8; 48];
        params[0] = SMB_COM_NONE;
        params[5..7].copy_from_slice(&(path.len() as u16).to_le_bytes());
        params[35..39].copy_from_slice(&disposition.to_le_bytes());
        params[39..43].copy_from_slice(&create_options.to_le_bytes());
        let mut data = Vec::with_capacity(path.len() + 2);
        data.push(0); // optional pad byte like OPL sends
        data.extend_from_slice(path.as_bytes());
        data.push(0);
        self.send_cmd(SMB_COM_NT_CREATE_ANDX, &params, &data)
    }

    fn read_andx(&mut self, fid: u16, offset: u64, count: u32) -> ParsedReply {
        let mut params = vec![0u8; 24];
        params[0] = SMB_COM_NONE;
        params[4..6].copy_from_slice(&fid.to_le_bytes());
        params[6..10].copy_from_slice(&((offset & 0xFFFF_FFFF) as u32).to_le_bytes());
        params[10..12].copy_from_slice(&((count & 0xFFFF) as u16).to_le_bytes());
        params[14..16].copy_from_slice(&(((count >> 16) & 0xFFFF) as u16).to_le_bytes());
        params[20..24].copy_from_slice(&((offset >> 32) as u32).to_le_bytes());
        self.send_cmd(SMB_COM_READ_ANDX, &params, &[])
    }

    fn write_andx(&mut self, fid: u16, offset: u64, payload: &[u8]) -> ParsedReply {
        // Header(32) + WC(1) + Params(28) + BC(2) = 63
        let data_off: u16 = 63;
        let mut params = vec![0u8; 28];
        params[0] = SMB_COM_NONE;
        params[4..6].copy_from_slice(&fid.to_le_bytes());
        params[6..10].copy_from_slice(&((offset & 0xFFFF_FFFF) as u32).to_le_bytes());
        params[18..20].copy_from_slice(&(((payload.len() >> 16) & 0xFFFF) as u16).to_le_bytes());
        params[20..22].copy_from_slice(&((payload.len() & 0xFFFF) as u16).to_le_bytes());
        params[22..24].copy_from_slice(&data_off.to_le_bytes());
        params[24..28].copy_from_slice(&((offset >> 32) as u32).to_le_bytes());
        self.send_cmd(SMB_COM_WRITE_ANDX, &params, payload)
    }

    fn close_fid(&mut self, fid: u16) -> ParsedReply {
        let mut params = vec![0u8; 6];
        params[0..2].copy_from_slice(&fid.to_le_bytes());
        self.send_cmd(SMB_COM_CLOSE, &params, &[])
    }

    fn trans2(&mut self, setup: u16, t_params: &[u8]) -> ParsedReply {
        // Header(32) + WC(1) + Params(30) + BC(2) = 65
        let param_off: u16 = 65;
        let mut params = vec![0u8; 30];
        params[0..2].copy_from_slice(&(t_params.len() as u16).to_le_bytes()); // TotalParamCount
        params[4..6].copy_from_slice(&16u16.to_le_bytes()); // MaxParamCount
        params[6..8].copy_from_slice(&4096u16.to_le_bytes()); // MaxDataCount
        params[18..20].copy_from_slice(&(t_params.len() as u16).to_le_bytes()); // ParamCount
        params[20..22].copy_from_slice(&param_off.to_le_bytes()); // ParamOffset
        params[26] = 1; // SetupCount
        params[28..30].copy_from_slice(&setup.to_le_bytes());
        self.send_cmd(SMB_COM_TRANS2, &params, t_params)
    }
}

fn start_test_server(root: &Path, allow_write: Arc<AtomicBool>) -> SmbServerHandle {
    let cfg = SmbServerConfig {
        bind_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
        port: 0, // ephemeral port for deterministic CI/local testing
        share_name: "games".to_string(),
        share_root: root.to_path_buf(),
        allow_write,
        restrict_to_lan: true,
        lan_subnet: None,
        allowed_client_ip: None,
        credentials: None,
    };
    SmbServerHandle::start(cfg, None).unwrap()
}

#[test]
fn test_share_sandbox_blocks_escapes_and_reserved_names() {
    let root = temp_share_dir("sandbox");
    let sh = Share::new("games", &root).unwrap();

    assert!(sh.resolve("\\DVD\\game.iso").is_some());
    assert!(sh.resolve("/CFG/SLUS_200.62.cfg").is_some());

    // Traversal, ADS, drive letters, reserved Windows names, trailing dots
    assert!(sh.resolve("..\\outside.txt").is_none());
    assert!(sh.resolve("DVD\\..\\..\\Windows\\win.ini").is_none());
    assert!(sh.resolve("C:\\Windows\\win.ini").is_none());
    assert!(sh.resolve("DVD\\game.iso:hidden").is_none());
    assert!(sh.resolve("DVD\\CON.iso").is_none());
    assert!(sh.resolve("DVD\\NUL").is_none());
    assert!(sh.resolve("DVD\\badname.").is_none());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_full_opl_workflow_iso_cfg_vmc_and_pagination() {
    let root = temp_share_dir("full_flow");

    // Seed 60 dummy ISO entries in DVD to test TRANS2 pagination across >2048B
    for i in 0..60 {
        let p = root.join("DVD").join(format!("SLUS_200.{:02}.Game_Title_{:02}.iso", i, i));
        fs::write(&p, format!("ISO_CONTENT_{:02}_PAYLOAD_DATA", i)).unwrap();
    }

    // Seed a 128 KiB test ISO for sequential + partial reads
    let iso_path = root.join("DVD").join("TestGame.iso");
    let iso_data: Vec<u8> = (0..(128 * 1024)).map(|i| (i % 251) as u8).collect();
    fs::write(&iso_path, &iso_data).unwrap();

    let allow_write = Arc::new(AtomicBool::new(true));
    let server = start_test_server(&root, Arc::clone(&allow_write));
    let port = server.bound_addr.port();

    let mut cli = OplTestClient::connect(port);

    // 1. NEGOTIATE: must return exact WordCount = 17, NT LM 0.12 index 1, guest mode, no UNICODE
    let neg = cli.negotiate();
    assert_eq!(neg.status, STATUS_SUCCESS);
    assert_eq!(neg.word_count, 17);
    assert_eq!(u16::from_le_bytes([neg.params[0], neg.params[1]]), 1);
    assert_eq!(neg.params[2], 0x00); // share-level plaintext guest
    let caps = u32::from_le_bytes(neg.params[19..23].try_into().unwrap());
    assert_eq!(caps & 0x0004, 0, "CAP_UNICODE must be OFF");
    assert_eq!(caps & CAP_LARGE_FILES, CAP_LARGE_FILES);

    // 2. SESSION_SETUP_ANDX (guest, empty password)
    let ss = cli.session_setup_guest();
    assert_eq!(ss.status, STATUS_SUCCESS);
    assert_eq!(cli.uid, 0x0800);
    assert_eq!(u16::from_le_bytes([ss.params[4], ss.params[5]]), 0x0001); // guest

    // 3. RAP NetShareEnum via IPC$
    let tc_ipc = cli.tree_connect("IPC$");
    assert_eq!(tc_ipc.status, STATUS_SUCCESS);
    let rap = cli.send_cmd(SMB_COM_TRANSACTION, &[0u8; 28], &[]);
    assert_eq!(rap.status, STATUS_SUCCESS);
    assert!(String::from_utf8_lossy(&rap.data).contains("games"));

    // 4. TREE_CONNECT_ANDX to 'games'
    let tc = cli.tree_connect("games");
    assert_eq!(tc.status, STATUS_SUCCESS);
    assert!(tc.data.starts_with(b"A:\0NTFS\0"));

    // 5. QUERY_INFORMATION_DISK & ECHO & CHECK_DIRECTORY
    let disk = cli.send_cmd(SMB_COM_QUERY_INFORMATION_DISK, &[], &[]);
    assert_eq!(disk.status, STATUS_SUCCESS);
    let echo = cli.send_cmd(SMB_COM_ECHO, &1u16.to_le_bytes(), b"OPLPING");
    assert_eq!(echo.status, STATUS_SUCCESS);
    assert_eq!(echo.data, b"OPLPING");
    let chk = cli.send_cmd(SMB_COM_CHECK_DIRECTORY, &[], b"\x04\\DVD\0");
    assert_eq!(chk.status, STATUS_SUCCESS);

    // 6. Paginated FIND_FIRST2 + FIND_NEXT2 across 61 files + '.' + '..' = 63 entries
    let mut ff_params = vec![0u8; 12];
    ff_params[2..4].copy_from_slice(&32u16.to_le_bytes()); // SearchCount
    ff_params[6..8].copy_from_slice(&SMB_FIND_FILE_BOTH_DIRECTORY_INFO.to_le_bytes());
    ff_params.extend_from_slice(b"\\DVD\\*\0");

    let ff = cli.trans2(TRANS2_FIND_FIRST2, &ff_params);
    assert_eq!(ff.status, STATUS_SUCCESS);
    let param_off = u16::from_le_bytes([ff.params[8], ff.params[9]]) as usize;
    let data_count = u16::from_le_bytes([ff.params[12], ff.params[13]]) as usize;
    assert!(data_count <= FIND_BATCH_MAX, "FIND batch exceeded 2048B IOP limit");
    let sid = u16::from_le_bytes([ff.raw[param_off], ff.raw[param_off + 1]]);
    let mut total_found = u16::from_le_bytes([ff.raw[param_off + 2], ff.raw[param_off + 3]]) as usize;
    let mut eos = u16::from_le_bytes([ff.raw[param_off + 4], ff.raw[param_off + 5]]);

    let mut pages = 1usize;
    while eos == 0 {
        let mut fn_params = vec![0u8; 12];
        fn_params[0..2].copy_from_slice(&sid.to_le_bytes());
        fn_params[2..4].copy_from_slice(&32u16.to_le_bytes());
        let fnext = cli.trans2(TRANS2_FIND_NEXT2, &fn_params);
        assert_eq!(fnext.status, STATUS_SUCCESS);
        let p_off = u16::from_le_bytes([fnext.params[8], fnext.params[9]]) as usize;
        let d_cnt = u16::from_le_bytes([fnext.params[12], fnext.params[13]]) as usize;
        assert!(d_cnt <= FIND_BATCH_MAX);
        total_found += u16::from_le_bytes([fnext.raw[p_off], fnext.raw[p_off + 1]]) as usize;
        eos = u16::from_le_bytes([fnext.raw[p_off + 2], fnext.raw[p_off + 3]]);
        pages += 1;
        assert!(pages < 50, "Infinite FIND_NEXT2 loop");
    }
    assert_eq!(total_found, 63);
    assert!(pages > 1, "Expected multi-page FIND_NEXT2 pagination");
    let fc = cli.send_cmd(SMB_COM_FIND_CLOSE2, &sid.to_le_bytes(), &[]);
    assert_eq!(fc.status, STATUS_SUCCESS);

    // 7. QUERY_PATH_INFORMATION (STANDARD_INFO)
    let mut qp = vec![0u8; 6];
    qp[0..2].copy_from_slice(&SMB_QUERY_FILE_STANDARD_INFO.to_le_bytes());
    qp.extend_from_slice(b"\\DVD\\TestGame.iso\0");
    let qpr = cli.trans2(TRANS2_QUERY_PATH_INFORMATION, &qp);
    assert_eq!(qpr.status, STATUS_SUCCESS);
    let d_off = u16::from_le_bytes([qpr.params[14], qpr.params[15]]) as usize;
    let reported_size = u64::from_le_bytes(qpr.raw[d_off + 8..d_off + 16].try_into().unwrap());
    assert_eq!(reported_size, iso_data.len() as u64);

    // 8. OPEN_ANDX + READ_ANDX sequential & partial ISO reads
    let op = cli.open_andx("\\DVD\\TestGame.iso", 0);
    assert_eq!(op.status, STATUS_SUCCESS);
    let iso_fid = u16::from_le_bytes([op.params[4], op.params[5]]);

    let r1 = cli.read_andx(iso_fid, 0, 61440);
    assert_eq!(r1.status, STATUS_SUCCESS);
    assert_eq!(u16::from_le_bytes([r1.params[12], r1.params[13]]), READ_ANDX_DATA_OFFSET);
    assert_eq!(r1.data, &iso_data[0..61440]);

    let r2 = cli.read_andx(iso_fid, 70000, 12345);
    assert_eq!(r2.status, STATUS_SUCCESS);
    assert_eq!(r2.data, &iso_data[70000..82345]);
    assert_eq!(cli.close_fid(iso_fid).status, STATUS_SUCCESS);

    // 9. CFG creation & shorter overwrite truncation via NT_CREATE_ANDX + WRITE_ANDX
    let c1 = cli.nt_create_andx("\\CFG\\SLUS_200.62.cfg", FILE_OVERWRITE_IF, 0);
    assert_eq!(c1.status, STATUS_SUCCESS);
    assert_eq!(u32::from_le_bytes(c1.params[7..11].try_into().unwrap()), FILE_CREATED);
    let cfg_fid = u16::from_le_bytes([c1.params[5], c1.params[6]]);
    let long_cfg = b"CfgVersion=8\n$ConfigSource=1\n$VMC_0=generic_0\nTitle=Long Game Name Here\n";
    let w1 = cli.write_andx(cfg_fid, 0, long_cfg);
    assert_eq!(w1.status, STATUS_SUCCESS);
    assert_eq!(cli.close_fid(cfg_fid).status, STATUS_SUCCESS);

    // Overwrite with shorter CFG -> MUST truncate stale tail bytes!
    let c2 = cli.nt_create_andx("\\CFG\\SLUS_200.62.cfg", FILE_OVERWRITE_IF, 0);
    assert_eq!(c2.status, STATUS_SUCCESS);
    assert_eq!(u32::from_le_bytes(c2.params[7..11].try_into().unwrap()), FILE_OVERWRITTEN);
    let cfg_fid2 = u16::from_le_bytes([c2.params[5], c2.params[6]]);
    let short_cfg = b"CfgVersion=8\n";
    assert_eq!(cli.write_andx(cfg_fid2, 0, short_cfg).status, STATUS_SUCCESS);
    assert_eq!(cli.close_fid(cfg_fid2).status, STATUS_SUCCESS);
    assert_eq!(fs::read(root.join("CFG").join("SLUS_200.62.cfg")).unwrap(), short_cfg);

    // 10. VMC mcemu workflow: create 8 KiB VMC, open via OPEN_ANDX write mode,
    // read -> write page -> immediately read back same page (zero stale buffer!)
    let vmc_disk = root.join("VMC").join("generic_0.bin");
    fs::write(&vmc_disk, vec![0xAAu8; 8192]).unwrap();
    let vop = cli.open_andx("\\VMC\\generic_0.bin", 2);
    assert_eq!(vop.status, STATUS_SUCCESS);
    let vmc_fid = u16::from_le_bytes([vop.params[4], vop.params[5]]);
    assert_eq!(cli.read_andx(vmc_fid, 512, 512).data, vec![0xAAu8; 512]);
    let new_page = vec![0x5Au8; 512];
    assert_eq!(cli.write_andx(vmc_fid, 512, &new_page).status, STATUS_SUCCESS);
    assert_eq!(cli.read_andx(vmc_fid, 512, 512).data, new_page);
    assert_eq!(cli.close_fid(vmc_fid).status, STATUS_SUCCESS);

    // 11. CREATE_DIRECTORY, RENAME, DELETE, DELETE_DIRECTORY
    assert_eq!(
        cli.send_cmd(SMB_COM_CREATE_DIRECTORY, &[], b"\x04\\THM\0").status,
        STATUS_SUCCESS
    );
    assert!(root.join("THM").is_dir());
    let ren_data = b"\x04\\CFG\\SLUS_200.62.cfg\0\x04\\CFG\\SLUS_200.62.bak\0";
    assert_eq!(cli.send_cmd(SMB_COM_RENAME, &[0u8; 2], ren_data).status, STATUS_SUCCESS);
    assert_eq!(
        cli.send_cmd(SMB_COM_DELETE, &[0u8; 2], b"\x04\\CFG\\SLUS_200.62.bak\0").status,
        STATUS_SUCCESS
    );
    assert_eq!(
        cli.send_cmd(SMB_COM_DELETE_DIRECTORY, &[], b"\x04\\THM\0").status,
        STATUS_SUCCESS
    );

    // 12. Toggle read-only live -> writes MUST fail with STATUS_ACCESS_DENIED
    allow_write.store(false, Ordering::SeqCst);
    assert_eq!(
        cli.nt_create_andx("\\CFG\\blocked.cfg", FILE_OVERWRITE_IF, 0).status,
        STATUS_ACCESS_DENIED
    );
    assert_eq!(
        cli.open_andx("\\VMC\\generic_0.bin", 2).status,
        STATUS_ACCESS_DENIED
    );
    assert_eq!(
        cli.send_cmd(SMB_COM_CREATE_DIRECTORY, &[], b"\x04\\NOPE\0").status,
        STATUS_ACCESS_DENIED
    );

    // Check metrics recorded real activity
    let m = server.metrics();
    assert!(m.bytes_read >= (61440 + 12345 + 1024));
    assert!(m.bytes_written >= (long_cfg.len() + short_cfg.len() + 512) as u64);
    assert_eq!(m.active_connections, 1);

    // Clean teardown
    assert_eq!(cli.send_cmd(SMB_COM_TREE_DISCONNECT, &[], &[]).status, STATUS_SUCCESS);
    assert_eq!(cli.send_cmd(SMB_COM_LOGOFF_ANDX, &[SMB_COM_NONE, 0, 0, 0], &[]).status, STATUS_SUCCESS);
    drop(cli);

    server.stop();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_large_dvd9_64bit_offset_read() {
    let root = temp_share_dir("dvd9");
    let big_iso = root.join("DVD").join("DVD9_Game.iso");

    // Create a 5 GiB sparse file on NTFS and write a signature beyond 4 GiB
    let high_offset: u64 = 0x1_0000_2000; // 4 GiB + 8 KiB
    let marker = b"PS2_DVD9_LAYER1_DATA_VERIFIED!";
    {
        File::create(&big_iso).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("fsutil")
                .args(["sparse", "setflag", big_iso.to_str().unwrap()])
                .status()
                .unwrap();
            assert!(status.success(), "fsutil sparse setflag failed");
        }
        let mut f = fs::OpenOptions::new().write(true).open(&big_iso).unwrap();
        f.seek(SeekFrom::Start(high_offset)).unwrap();
        f.write_all(marker).unwrap();
        f.sync_all().unwrap();
    }

    let server = start_test_server(&root, Arc::new(AtomicBool::new(false)));
    let mut cli = OplTestClient::connect(server.bound_addr.port());
    assert_eq!(cli.negotiate().status, STATUS_SUCCESS);
    assert_eq!(cli.session_setup_guest().status, STATUS_SUCCESS);
    assert_eq!(cli.tree_connect("games").status, STATUS_SUCCESS);

    let op = cli.open_andx("\\DVD\\DVD9_Game.iso", 0);
    assert_eq!(op.status, STATUS_SUCCESS);
    let fid = u16::from_le_bytes([op.params[4], op.params[5]]);

    let rd = cli.read_andx(fid, high_offset, marker.len() as u32);
    assert_eq!(rd.status, STATUS_SUCCESS);
    assert_eq!(rd.data, marker);

    server.stop();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_concurrent_clients_and_abrupt_disconnect_and_restart() {
    let root = temp_share_dir("concurrent");
    let iso_path = root.join("DVD").join("Multi.iso");
    let payload: Vec<u8> = (0..32768).map(|i| (i * 7 % 256) as u8).collect();
    fs::write(&iso_path, &payload).unwrap();

    let server = start_test_server(&root, Arc::new(AtomicBool::new(true)));
    let port = server.bound_addr.port();

    // Abrupt disconnect mid-frame should not affect other clients or crash the server
    {
        let mut raw_sock = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        raw_sock.write_all(&[0x00, 0x00, 0x00, 0x40, 0xFF, b'S']).unwrap();
        drop(raw_sock);
    }

    // 4 simultaneous clients reading concurrently
    let mut handles = Vec::new();
    for _ in 0..4 {
        let expected = payload.clone();
        handles.push(thread::spawn(move || {
            let mut cli = OplTestClient::connect(port);
            assert_eq!(cli.negotiate().status, STATUS_SUCCESS);
            assert_eq!(cli.session_setup_guest().status, STATUS_SUCCESS);
            assert_eq!(cli.tree_connect("games").status, STATUS_SUCCESS);
            let op = cli.open_andx("\\DVD\\Multi.iso", 0);
            let fid = u16::from_le_bytes([op.params[4], op.params[5]]);
            let rd = cli.read_andx(fid, 0, expected.len() as u32);
            assert_eq!(rd.status, STATUS_SUCCESS);
            assert_eq!(rd.data, expected);
            assert_eq!(cli.close_fid(fid).status, STATUS_SUCCESS);
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    // Stop and restart on the exact same port cleanly
    server.stop();
    let server2 = SmbServerHandle::start(
        SmbServerConfig {
            bind_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port,
            share_name: "games".to_string(),
            share_root: root.clone(),
            allow_write: Arc::new(AtomicBool::new(true)),
            restrict_to_lan: true,
            lan_subnet: None,
            allowed_client_ip: None,
            credentials: None,
        },
        None,
    )
    .unwrap();

    let mut cli = OplTestClient::connect(port);
    assert_eq!(cli.negotiate().status, STATUS_SUCCESS);
    server2.stop();
    let _ = fs::remove_dir_all(&root);
}
