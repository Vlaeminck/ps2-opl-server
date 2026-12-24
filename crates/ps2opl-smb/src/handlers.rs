use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::protocol::*;
use crate::server::ServerContext;
use crate::session::{ConnState, OpenFile, SearchState, TreeTarget};
use crate::{EventLevel, SmbEvent};

pub enum ReplyData {
    Inline(Vec<u8>),
    /// Zero-copy slice into `conn.io_buf[..len]` (used on READ_ANDX hot path)
    IoBuf(usize),
}

pub struct Reply {
    pub status: u32,
    pub params: Vec<u8>,
    pub data: ReplyData,
    pub uid_override: Option<u16>,
    pub tid_override: Option<u16>,
}

impl Reply {
    pub fn ok(params: Vec<u8>, data: Vec<u8>) -> Self {
        Self {
            status: STATUS_SUCCESS,
            params,
            data: ReplyData::Inline(data),
            uid_override: None,
            tid_override: None,
        }
    }

    pub fn ok_io_buf(params: Vec<u8>, len: usize) -> Self {
        Self {
            status: STATUS_SUCCESS,
            params,
            data: ReplyData::IoBuf(len),
            uid_override: None,
            tid_override: None,
        }
    }

    pub fn err(status: u32) -> Self {
        Self {
            status,
            params: Vec::new(),
            data: ReplyData::Inline(Vec::new()),
            uid_override: None,
            tid_override: None,
        }
    }
}

fn is_pre_logon_cmd(cmd: u8) -> bool {
    matches!(
        cmd,
        SMB_COM_NEGOTIATE | SMB_COM_SESSION_SETUP_ANDX | SMB_COM_ECHO | SMB_COM_LOGOFF_ANDX
    )
}

pub fn dispatch(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    conn.requests += 1;
    ctx.metrics.requests_processed.fetch_add(1, Ordering::Relaxed);
    ctx.touch_client(conn.peer, None);

    if ctx.credentials.is_some() && !conn.logged_on && !is_pre_logon_cmd(req.cmd) {
        ctx.emit(SmbEvent::smb(
            EventLevel::Warn,
            Some(conn.peer.ip()),
            Some(cmd_name(req.cmd)),
            None,
            "Comando rechazado: sesión no autenticada",
            Some("STATUS_ACCESS_DENIED"),
        ));
        return Reply::err(STATUS_ACCESS_DENIED);
    }

    match req.cmd {
        SMB_COM_NEGOTIATE => h_negotiate(ctx, conn, req),
        SMB_COM_SESSION_SETUP_ANDX => h_session_setup(ctx, conn, req),
        SMB_COM_LOGOFF_ANDX => h_logoff(conn),
        SMB_COM_TREE_CONNECT_ANDX => h_tree_connect(ctx, conn, req),
        SMB_COM_TREE_DISCONNECT => h_tree_disconnect(conn, req),
        SMB_COM_OPEN_ANDX => h_open_andx(ctx, conn, req),
        SMB_COM_NT_CREATE_ANDX => h_nt_create_andx(ctx, conn, req),
        SMB_COM_READ_ANDX => h_read_andx(ctx, conn, req),
        SMB_COM_WRITE_ANDX => h_write_andx(ctx, conn, req),
        SMB_COM_CLOSE => h_close(ctx, conn, req),
        SMB_COM_FLUSH => h_flush(conn, req),
        SMB_COM_ECHO => h_echo(req),
        SMB_COM_QUERY_INFORMATION_DISK => h_query_disk(),
        SMB_COM_CHECK_DIRECTORY => h_check_directory(conn, req),
        SMB_COM_CREATE_DIRECTORY => h_create_directory(ctx, conn, req),
        SMB_COM_DELETE_DIRECTORY => h_delete_directory(ctx, conn, req),
        SMB_COM_DELETE => h_delete(ctx, conn, req),
        SMB_COM_RENAME => h_rename(ctx, conn, req),
        SMB_COM_TRANS2 => h_trans2(ctx, conn, req),
        SMB_COM_FIND_CLOSE2 => h_find_close2(conn, req),
        SMB_COM_TRANSACTION => h_transaction(ctx),
        _ => {
            ctx.emit(SmbEvent::smb(
                EventLevel::Debug,
                Some(conn.peer.ip()),
                Some(cmd_name(req.cmd)),
                None,
                format!("Comando SMB no soportado: 0x{:02X}", req.cmd),
                Some("STATUS_NOT_IMPLEMENTED"),
            ));
            Reply::err(STATUS_NOT_IMPLEMENTED)
        }
    }
}

// ---------------------------------------------------------------------------
// 0x72 SMB_COM_NEGOTIATE
// ---------------------------------------------------------------------------
fn h_negotiate(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let mut dialects: Vec<String> = Vec::new();
    let d = req.data;
    let mut i = 0usize;
    while i < d.len() {
        if d[i] == 0x02 {
            let start = i + 1;
            let end = d[start..]
                .iter()
                .position(|&b| b == 0)
                .map(|p| start + p)
                .unwrap_or(d.len());
            dialects.push(decode_ascii_z(&d[start..end]));
            i = end + 1;
        } else {
            i += 1;
        }
    }

    let idx = dialects
        .iter()
        .position(|s| s == "NT LM 0.12")
        .unwrap_or(0) as u16;

    // Exact 17-word (34-byte) NT LM 0.12 negotiate response.
    // WordCount MUST be 17 or OPL retries indefinitely.
    let mut params = Vec::with_capacity(34);
    params.extend_from_slice(&idx.to_le_bytes()); // DialectIndex (u16)
    params.push(0x00); // SecurityMode: share-level + plaintext (guest, no challenge)
    params.extend_from_slice(&1u16.to_le_bytes()); // MaxMpxCount
    params.extend_from_slice(&1u16.to_le_bytes()); // MaxNumberVcs
    params.extend_from_slice(&65535u32.to_le_bytes()); // MaxBufferSize (>= OPL 8192)
    params.extend_from_slice(&65536u32.to_le_bytes()); // MaxRawSize
    params.extend_from_slice(&0u32.to_le_bytes()); // SessionKey
    params.extend_from_slice(&SERVER_CAPS.to_le_bytes()); // Capabilities (no UNICODE)
    params.extend_from_slice(&0i64.to_le_bytes()); // SystemTime
    params.extend_from_slice(&0i16.to_le_bytes()); // ServerTimeZone
    params.push(0x00); // EncryptionKeyLength = 0 (no challenge)
    debug_assert_eq!(params.len(), 34);

    let data = b"WORKGROUP\0".to_vec();

    ctx.emit(SmbEvent::smb(
        EventLevel::Info,
        Some(conn.peer.ip()),
        Some("NEGOTIATE"),
        None,
        "Negociación SMBv1 (NT LM 0.12) completada.",
        Some("OK"),
    ));

    Reply::ok(params, data)
}

// ---------------------------------------------------------------------------
// 0x73 SMB_COM_SESSION_SETUP_ANDX
// ---------------------------------------------------------------------------
fn parse_session_setup(req: &SmbRequest<'_>) -> (String, String) {
    if req.word_count < 13 || req.params.len() < 18 {
        return (String::new(), String::new());
    }
    let ansi_len = read_u16_le(req.params, 14).unwrap_or(0) as usize;
    let uni_len = read_u16_le(req.params, 16).unwrap_or(0) as usize;
    let d = req.data;
    let ansi_end = ansi_len.min(d.len());
    let ansi_pw = &d[..ansi_end];
    let uni_end = ansi_end.saturating_add(uni_len).min(d.len());
    let uni_pw = &d[ansi_end..uni_end];
    let account = decode_ascii_z(&d[uni_end..]);

    let mut password = decode_ascii_z(ansi_pw);
    if password.is_empty() && uni_pw.len() >= 2 {
        let u16s: Vec<u16> = uni_pw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&v| v != 0)
            .collect();
        password = String::from_utf16_lossy(&u16s);
    }
    (account, password)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn h_session_setup(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let mut action: u16 = 0x0001; // logged on as guest
    if let Some((ref expected_user, ref expected_pass)) = ctx.credentials {
        let (account, password) = parse_session_setup(req);
        let user_ok = account.eq_ignore_ascii_case(expected_user);
        let pass_ok = constant_time_eq(password.as_bytes(), expected_pass.as_bytes());
        if !user_ok || !pass_ok {
            conn.logged_on = false;
            ctx.emit(SmbEvent::smb(
                EventLevel::Warn,
                Some(conn.peer.ip()),
                Some("SESSION_SETUP"),
                None,
                format!("Autenticación rechazada para usuario '{}'", account),
                Some("STATUS_LOGON_FAILURE"),
            ));
            return Reply::err(STATUS_LOGON_FAILURE);
        }
        action = 0x0000;
    }

    conn.logged_on = true;
    if conn.uid == 0 {
        conn.uid = 0x0800;
    }

    let mut params = Vec::with_capacity(6);
    params.push(SMB_COM_NONE);
    params.push(0);
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.extend_from_slice(&action.to_le_bytes()); // Action

    let data = b"OPLSMB\0OPLSMB\0".to_vec();

    ctx.emit(SmbEvent::smb(
        EventLevel::Success,
        Some(conn.peer.ip()),
        Some("SESSION_SETUP"),
        None,
        if action == 0x0001 {
            "Sesión guest establecida."
        } else {
            "Sesión autenticada establecida."
        },
        Some("OK"),
    ));

    let mut r = Reply::ok(params, data);
    r.uid_override = Some(conn.uid);
    r
}

// ---------------------------------------------------------------------------
// 0x74 SMB_COM_LOGOFF_ANDX
// ---------------------------------------------------------------------------
fn h_logoff(conn: &mut ConnState) -> Reply {
    conn.logged_on = false;
    let params = vec![SMB_COM_NONE, 0, 0, 0];
    Reply::ok(params, Vec::new())
}

// ---------------------------------------------------------------------------
// 0x75 SMB_COM_TREE_CONNECT_ANDX
// ---------------------------------------------------------------------------
fn parse_tree_connect_share(req: &SmbRequest<'_>) -> String {
    let pwlen = if req.word_count >= 4 {
        read_u16_le(req.params, 6).unwrap_or(1) as usize
    } else {
        1
    };
    let off = pwlen.min(req.data.len());
    let path = decode_ascii_z(&req.data[off..]);
    let normalized = path.replace('/', "\\");
    normalized
        .trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_string()
}

fn h_tree_connect(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let share_name = parse_tree_connect_share(req);
    let tid = conn.alloc_tid();

    let service: &[u8] = if share_name.eq_ignore_ascii_case("IPC$") {
        conn.trees.insert(tid, TreeTarget::Ipc);
        b"IPC\0"
    } else {
        // Lenient single-share match (same as smbserver_opl.py for OPL compatibility)
        let sh = ctx.share.clone();
        conn.trees.insert(tid, TreeTarget::Share(sh));
        b"A:\0"
    };

    let mut params = Vec::with_capacity(6);
    params.push(SMB_COM_NONE);
    params.push(0);
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.extend_from_slice(&0x0001u16.to_le_bytes()); // OptionalSupport

    let mut data = Vec::with_capacity(service.len() + 5);
    data.extend_from_slice(service);
    data.extend_from_slice(b"NTFS\0");

    ctx.emit(SmbEvent::smb(
        EventLevel::Success,
        Some(conn.peer.ip()),
        Some("TREE_CONNECT"),
        Some(share_name.clone()),
        format!("Recurso compartido '{}' conectado (TID {}).", share_name, tid),
        Some("OK"),
    ));

    let mut r = Reply::ok(params, data);
    r.tid_override = Some(tid);
    r
}

// ---------------------------------------------------------------------------
// 0x71 SMB_COM_TREE_DISCONNECT
// ---------------------------------------------------------------------------
fn h_tree_disconnect(conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    conn.trees.remove(&req.tid);
    Reply::ok(Vec::new(), Vec::new())
}

// ---------------------------------------------------------------------------
// 0x2D SMB_COM_OPEN_ANDX (cdvdman in-game ISO open + mcemu VMC open)
// ---------------------------------------------------------------------------
fn h_open_andx(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let Some(sh) = conn.share_for_tid(req.tid).cloned() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let name = decode_ascii_z(req.data);
    let Some(local) = sh.resolve(&name) else {
        ctx.emit(SmbEvent::files(
            EventLevel::Warn,
            Some(conn.peer.ip()),
            Some("OPEN_ANDX"),
            Some(name),
            "Ruta rechazada por seguridad (fuera del recurso compartido).",
            Some("STATUS_ACCESS_DENIED"),
        ));
        return Reply::err(STATUS_ACCESS_DENIED);
    };

    if !local.is_file() {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }

    // Check if client explicitly requested write access when read-only is enabled
    // OpenAndX params: AndX(4), Flags(2), AccessMode(2) at offset 6
    let access_mode = read_u16_le(req.params, 6).unwrap_or(0) & 0x0007;
    if (access_mode == 1 || access_mode == 2) && !ctx.allow_write() {
        ctx.emit(SmbEvent::files(
            EventLevel::Warn,
            Some(conn.peer.ip()),
            Some("OPEN_ANDX"),
            Some(sh.display_relative(&local)),
            "Apertura de escritura denegada (modo solo lectura activo).",
            Some("STATUS_ACCESS_DENIED"),
        ));
        return Reply::err(STATUS_ACCESS_DENIED);
    }

    let rel = sh.display_relative(&local);
    let of = match OpenFile::open(local, rel.clone(), false) {
        Ok(f) => f,
        Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
    };
    let size = of.size;
    let fid = conn.alloc_fid();
    conn.files.insert(fid, of);
    ctx.touch_client(conn.peer, Some(rel.clone()));

    ctx.emit(SmbEvent::files(
        EventLevel::Info,
        Some(conn.peer.ip()),
        Some("OPEN_ANDX"),
        Some(rel.clone()),
        format!("Archivo abierto: {} ({:.2} MB, FID 0x{:04X}).", rel, size as f64 / 1_048_576.0, fid),
        Some("OK"),
    ));

    // 15 words (30 bytes)
    let mut params = Vec::with_capacity(30);
    params.push(SMB_COM_NONE);
    params.push(0);
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.extend_from_slice(&fid.to_le_bytes()); // FID
    params.extend_from_slice(&0u16.to_le_bytes()); // FileAttributes
    params.extend_from_slice(&0u32.to_le_bytes()); // LastWriteTime
    params.extend_from_slice(&((size & 0xFFFF_FFFF) as u32).to_le_bytes()); // FileSize (low 32)
    params.extend_from_slice(&0u16.to_le_bytes()); // GrantedAccess
    params.extend_from_slice(&0u16.to_le_bytes()); // FileType
    params.extend_from_slice(&0u16.to_le_bytes()); // IPCState
    params.extend_from_slice(&0x0001u16.to_le_bytes()); // Action (existed/opened)
    params.extend_from_slice(&0u32.to_le_bytes()); // ServerFID
    params.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    debug_assert_eq!(params.len(), 30);

    Reply::ok(params, Vec::new())
}

// ---------------------------------------------------------------------------
// 0xA2 SMB_COM_NT_CREATE_ANDX (OPL ioman: opens, O_CREAT, O_TRUNC for CFG/VMC)
// ---------------------------------------------------------------------------
fn h_nt_create_andx(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let Some(sh) = conn.share_for_tid(req.tid).cloned() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    if req.params.len() < 39 {
        return Reply::err(STATUS_ACCESS_DENIED);
    }

    let name_len = read_u16_le(req.params, 5).unwrap_or(0) as usize;
    let disposition = read_u32_le(req.params, 35).unwrap_or(FILE_OPEN);
    let create_options = if req.params.len() >= 43 {
        read_u32_le(req.params, 39).unwrap_or(0)
    } else {
        0
    };
    if disposition > FILE_OVERWRITE_IF {
        return Reply::err(STATUS_ACCESS_DENIED);
    }

    let raw = if req.data.first() == Some(&0) {
        &req.data[1..]
    } else {
        req.data
    };
    let slice_len = name_len.min(raw.len());
    let name = decode_ascii_z(&raw[..slice_len]);

    let Some(local) = sh.resolve(&name) else {
        ctx.emit(SmbEvent::files(
            EventLevel::Warn,
            Some(conn.peer.ip()),
            Some("NT_CREATE_ANDX"),
            Some(name),
            "Ruta rechazada por seguridad (fuera del recurso compartido).",
            Some("STATUS_ACCESS_DENIED"),
        ));
        return Reply::err(STATUS_ACCESS_DENIED);
    };

    let rel = sh.display_relative(&local);
    let exists = local.exists();
    let requested_dir = (create_options & FILE_DIRECTORY_FILE) != 0;
    let mut action = FILE_OPENED;

    if exists {
        let is_dir = local.is_dir();
        if disposition == FILE_CREATE {
            return Reply::err(STATUS_OBJECT_NAME_COLLISION);
        }
        if requested_dir && !is_dir {
            return Reply::err(STATUS_ACCESS_DENIED);
        }
        if matches!(disposition, FILE_SUPERSEDE | FILE_OVERWRITE | FILE_OVERWRITE_IF) {
            if !ctx.allow_write() || is_dir {
                ctx.emit(SmbEvent::files(
                    EventLevel::Warn,
                    Some(conn.peer.ip()),
                    Some("NT_CREATE_ANDX"),
                    Some(rel),
                    "Sobrescritura denegada (modo solo lectura activo o directorio).",
                    Some("STATUS_ACCESS_DENIED"),
                ));
                return Reply::err(STATUS_ACCESS_DENIED);
            }
            // Truncate immediately to match O_TRUNC (prevents stale tail bytes on shorter CFGs)
            if OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&local)
                .is_err()
            {
                return Reply::err(STATUS_ACCESS_DENIED);
            }
            action = if disposition == FILE_SUPERSEDE {
                FILE_SUPERSEDED
            } else {
                FILE_OVERWRITTEN
            };
        }
    } else {
        if matches!(disposition, FILE_OPEN | FILE_OVERWRITE) {
            return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
        }
        if !ctx.allow_write() {
            ctx.emit(SmbEvent::files(
                EventLevel::Warn,
                Some(conn.peer.ip()),
                Some("NT_CREATE_ANDX"),
                Some(rel),
                "Creación de archivo denegada (modo solo lectura activo).",
                Some("STATUS_ACCESS_DENIED"),
            ));
            return Reply::err(STATUS_ACCESS_DENIED);
        }
        let Some(parent) = local.parent() else {
            return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
        };
        if !parent.is_dir() {
            return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
        }
        if requested_dir {
            match fs::create_dir(&local) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Reply::err(STATUS_OBJECT_NAME_COLLISION);
                }
                Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
            }
        } else {
            match OpenOptions::new().write(true).create_new(true).open(&local) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Reply::err(STATUS_OBJECT_NAME_COLLISION);
                }
                Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
            }
        }
        action = FILE_CREATED;
    }

    let is_dir = local.is_dir();
    let mtime = fs::metadata(&local)
        .and_then(|m| m.modified())
        .map(system_time_to_filetime)
        .unwrap_or(0);

    let of = match OpenFile::open(local, rel.clone(), is_dir) {
        Ok(f) => f,
        Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
    };
    let size = of.size;
    let fid = conn.alloc_fid();
    conn.files.insert(fid, of);
    if !is_dir {
        ctx.touch_client(conn.peer, Some(rel.clone()));
    }

    let action_desc = match action {
        FILE_CREATED => "creado",
        FILE_OVERWRITTEN | FILE_SUPERSEDED => "sobrescrito",
        _ => "abierto",
    };
    ctx.emit(SmbEvent::files(
        if action == FILE_CREATED {
            EventLevel::Success
        } else {
            EventLevel::Info
        },
        Some(conn.peer.ip()),
        Some("NT_CREATE_ANDX"),
        Some(rel.clone()),
        format!(
            "{} {}: {} (FID 0x{:04X}).",
            if is_dir { "Carpeta" } else { "Archivo" },
            action_desc,
            rel,
            fid
        ),
        Some("OK"),
    ));

    // Exact 34-word (68-byte) NT_CREATE_ANDX response params (<BBHBHIqqqqIQQHHB)
    let mut params = Vec::with_capacity(68);
    params.push(SMB_COM_NONE); // AndXCommand
    params.push(0); // AndXReserved
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.push(0); // OpLockLevel
    params.extend_from_slice(&fid.to_le_bytes()); // FID
    params.extend_from_slice(&action.to_le_bytes()); // CreateAction
    params.extend_from_slice(&mtime.to_le_bytes()); // CreationTime
    params.extend_from_slice(&mtime.to_le_bytes()); // LastAccessTime
    params.extend_from_slice(&mtime.to_le_bytes()); // LastWriteTime
    params.extend_from_slice(&mtime.to_le_bytes()); // ChangeTime
    params.extend_from_slice(
        &(if is_dir { ATTR_DIRECTORY } else { ATTR_NORMAL }).to_le_bytes(),
    ); // ExtFileAttributes
    params.extend_from_slice(&size.to_le_bytes()); // AllocationSize
    params.extend_from_slice(&size.to_le_bytes()); // EndOfFile
    params.extend_from_slice(&0u16.to_le_bytes()); // FileType (disk)
    params.extend_from_slice(&0u16.to_le_bytes()); // DeviceState
    params.push(if is_dir { 1 } else { 0 }); // Directory
    debug_assert_eq!(params.len(), 68);

    Reply::ok(params, Vec::new())
}

// ---------------------------------------------------------------------------
// 0x2E SMB_COM_READ_ANDX (HOT PATH: ISO streaming & VMC reads)
// ---------------------------------------------------------------------------
fn h_read_andx(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let p = req.params;
    if p.len() < 16 {
        return Reply::err(STATUS_ACCESS_DENIED);
    }
    let fid = read_u16_le(p, 4).unwrap_or(0);
    let off_low = read_u32_le(p, 6).unwrap_or(0) as u64;
    let max_low = read_u16_le(p, 10).unwrap_or(0) as u32;
    let max_high = read_u16_le(p, 14).unwrap_or(0) as u32;
    let off_high = if p.len() >= 24 {
        read_u32_le(p, 20).unwrap_or(0) as u64
    } else {
        0
    };

    let max_count = max_low | (max_high << 16);
    let requested = (max_count as usize).min(0xFFFF);
    let offset = off_low | (off_high << 32);

    let (read_n, first_read_path) = {
        let Some(of) = conn.files.get_mut(&fid) else {
            return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
        };
        if of.is_dir {
            return Reply::err(STATUS_ACCESS_DENIED);
        }
        let buf = &mut conn.io_buf[..requested];
        let n = match of.read_at(offset, buf) {
            Ok(n) => n,
            Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
        };
        let log_first = if !of.read_logged {
            of.read_logged = true;
            Some((of.display_path.clone(), of.size))
        } else {
            None
        };
        (n, log_first)
    };

    conn.bytes_read = conn.bytes_read.saturating_add(read_n as u64);
    ctx.metrics
        .bytes_read
        .fetch_add(read_n as u64, Ordering::Relaxed);

    if let Some((path_str, total_size)) = first_read_path {
        ctx.emit(SmbEvent::files(
            EventLevel::Info,
            Some(conn.peer.ip()),
            Some("READ_ANDX"),
            Some(path_str.clone()),
            format!(
                "Leyendo {} ({:.2} MB) desde offset {}.",
                path_str,
                total_size as f64 / 1_048_576.0,
                offset
            ),
            Some("OK"),
        ));
    }

    // 12 words (24 bytes): <BBHHHHHHI6s, DataOffset = 59
    let mut params = Vec::with_capacity(24);
    params.push(SMB_COM_NONE);
    params.push(0);
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.extend_from_slice(&0u16.to_le_bytes()); // Remaining
    params.extend_from_slice(&0u16.to_le_bytes()); // DataCompactionMode
    params.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    params.extend_from_slice(&((read_n & 0xFFFF) as u16).to_le_bytes()); // DataLengthLow
    params.extend_from_slice(&READ_ANDX_DATA_OFFSET.to_le_bytes()); // DataOffset = 59
    params.extend_from_slice(&((read_n >> 16) as u32).to_le_bytes()); // DataLengthHigh
    params.extend_from_slice(&[0u8; 6]); // Reserved2
    debug_assert_eq!(params.len(), 24);

    // Zero-copy hot path: send directly from conn.io_buf[..read_n] without heap allocation
    Reply::ok_io_buf(params, read_n)
}

// ---------------------------------------------------------------------------
// 0x2F SMB_COM_WRITE_ANDX (CFG saves & VMC writes)
// ---------------------------------------------------------------------------
fn h_write_andx(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    if !ctx.allow_write() {
        ctx.emit(SmbEvent::smb(
            EventLevel::Warn,
            Some(conn.peer.ip()),
            Some("WRITE_ANDX"),
            None,
            "Escritura rechazada: el modo solo lectura está activado.",
            Some("STATUS_ACCESS_DENIED"),
        ));
        return Reply::err(STATUS_ACCESS_DENIED);
    }

    let p = req.params;
    if p.len() < 24 {
        return Reply::err(STATUS_ACCESS_DENIED);
    }
    let fid = read_u16_le(p, 4).unwrap_or(0);
    let off_low = read_u32_le(p, 6).unwrap_or(0) as u64;
    let dlen_high = read_u16_le(p, 18).unwrap_or(0) as usize;
    let dlen_low = read_u16_le(p, 20).unwrap_or(0) as usize;
    let data_off = read_u16_le(p, 22).unwrap_or(0) as usize;
    let off_high = if p.len() >= 28 {
        read_u32_le(p, 24).unwrap_or(0) as u64
    } else {
        0
    };

    let n = dlen_low | (dlen_high << 16);
    let offset = off_low | (off_high << 32);
    let end = data_off.saturating_add(n).min(req.raw.len());
    if data_off > req.raw.len() {
        return Reply::err(STATUS_ACCESS_DENIED);
    }
    let payload = &req.raw[data_off..end];

    let Some(of) = conn.files.get_mut(&fid) else {
        return Reply::err(STATUS_ACCESS_DENIED);
    };
    let written = match of.write_at(offset, payload) {
        Ok(w) => w,
        Err(_) => return Reply::err(STATUS_ACCESS_DENIED),
    };
    let display_path = of.display_path.clone();

    conn.bytes_written = conn.bytes_written.saturating_add(written as u64);
    ctx.metrics
        .bytes_written
        .fetch_add(written as u64, Ordering::Relaxed);

    ctx.emit(SmbEvent::files(
        EventLevel::Debug,
        Some(conn.peer.ip()),
        Some("WRITE_ANDX"),
        Some(display_path.clone()),
        format!("Escritos {} bytes en {} (offset {}).", written, display_path, offset),
        Some("OK"),
    ));

    // 6 words (12 bytes): <BBHHHHH
    let mut params = Vec::with_capacity(12);
    params.push(SMB_COM_NONE);
    params.push(0);
    params.extend_from_slice(&0u16.to_le_bytes()); // AndXOffset
    params.extend_from_slice(&((written & 0xFFFF) as u16).to_le_bytes()); // CountLow
    params.extend_from_slice(&0u16.to_le_bytes()); // Remaining
    params.extend_from_slice(&((written >> 16) as u16).to_le_bytes()); // CountHigh
    params.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    debug_assert_eq!(params.len(), 12);

    Reply::ok(params, Vec::new())
}

// ---------------------------------------------------------------------------
// 0x04 SMB_COM_CLOSE & 0x05 SMB_COM_FLUSH
// ---------------------------------------------------------------------------
fn h_close(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let fid = read_u16_le(req.params, 0).unwrap_or(0);
    if let Some(of) = conn.files.remove(&fid) {
        let _ = of.flush();
        if !of.is_dir {
            ctx.emit(SmbEvent::files(
                EventLevel::Debug,
                Some(conn.peer.ip()),
                Some("CLOSE"),
                Some(of.display_path.clone()),
                format!("Archivo cerrado: {} (FID 0x{:04X}).", of.display_path, fid),
                Some("OK"),
            ));
        }
    }
    Reply::ok(Vec::new(), Vec::new())
}

fn h_flush(conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let fid = read_u16_le(req.params, 0).unwrap_or(0);
    if let Some(of) = conn.files.get(&fid) {
        let _ = of.flush();
    }
    Reply::ok(Vec::new(), Vec::new())
}

// ---------------------------------------------------------------------------
// 0x2B SMB_COM_ECHO & 0x80 SMB_COM_QUERY_INFORMATION_DISK
// ---------------------------------------------------------------------------
fn h_echo(req: &SmbRequest<'_>) -> Reply {
    Reply::ok(1u16.to_le_bytes().to_vec(), req.data.to_vec())
}

fn h_query_disk() -> Reply {
    let mut params = Vec::with_capacity(10);
    params.extend_from_slice(&0xFFFFu16.to_le_bytes()); // TotalUnits
    params.extend_from_slice(&64u16.to_le_bytes()); // BlocksPerUnit
    params.extend_from_slice(&512u16.to_le_bytes()); // BlockSize
    params.extend_from_slice(&0xFFFFu16.to_le_bytes()); // FreeUnits
    params.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    Reply::ok(params, Vec::new())
}

// ---------------------------------------------------------------------------
// Directory & File Management: CHECK_DIR, CREATE_DIR, DELETE, DELETE_DIR, RENAME
// ---------------------------------------------------------------------------
fn parse_buffer_names(mut data: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    while data.first() == Some(&0x04) {
        data = &data[1..];
        let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
        names.push(decode_ascii_z(&data[..end]));
        if end < data.len() {
            data = &data[end + 1..];
        } else {
            break;
        }
    }
    names
}

fn h_check_directory(conn: &ConnState, req: &SmbRequest<'_>) -> Reply {
    let Some(sh) = conn.share_for_tid(req.tid) else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let raw = if req.data.first() == Some(&0x04) {
        &req.data[1..]
    } else {
        req.data
    };
    let name = decode_ascii_z(raw);
    let query = if name.is_empty() { "\\" } else { &name };
    if let Some(local) = sh.resolve(query) {
        if local.is_dir() {
            return Reply::ok(Vec::new(), Vec::new());
        }
    }
    Reply::err(STATUS_OBJECT_NAME_NOT_FOUND)
}

fn h_create_directory(ctx: &ServerContext, conn: &ConnState, req: &SmbRequest<'_>) -> Reply {
    if !ctx.allow_write() {
        return Reply::err(STATUS_ACCESS_DENIED);
    }
    let Some(sh) = conn.share_for_tid(req.tid) else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let raw = if req.data.first() == Some(&0x04) {
        &req.data[1..]
    } else {
        req.data
    };
    let name = decode_ascii_z(raw);
    let Some(local) = sh.resolve(&name) else {
        return Reply::err(STATUS_ACCESS_DENIED);
    };
    if local.exists() {
        return Reply::err(STATUS_OBJECT_NAME_COLLISION);
    }
    let Some(parent) = local.parent() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    if !parent.is_dir() {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    match fs::create_dir(&local) {
        Ok(()) => {
            let rel = sh.display_relative(&local);
            ctx.emit(SmbEvent::files(
                EventLevel::Success,
                Some(conn.peer.ip()),
                Some("CREATE_DIRECTORY"),
                Some(rel.clone()),
                format!("Carpeta creada: {}.", rel),
                Some("OK"),
            ));
            Reply::ok(Vec::new(), Vec::new())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Reply::err(STATUS_OBJECT_NAME_COLLISION)
        }
        Err(_) => Reply::err(STATUS_ACCESS_DENIED),
    }
}

fn writable_target(ctx: &ServerContext, conn: &ConnState, tid: u16, name: &str) -> Result<PathBuf, u32> {
    if !ctx.allow_write() {
        return Err(STATUS_ACCESS_DENIED);
    }
    let Some(sh) = conn.share_for_tid(tid) else {
        return Err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let Some(local) = sh.resolve(name) else {
        return Err(STATUS_ACCESS_DENIED);
    };
    if sh.is_root(&local) {
        return Err(STATUS_ACCESS_DENIED);
    }
    Ok(local)
}

fn h_delete(ctx: &ServerContext, conn: &ConnState, req: &SmbRequest<'_>) -> Reply {
    let names = parse_buffer_names(req.data);
    let Some(first) = names.first() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let local = match writable_target(ctx, conn, req.tid, first) {
        Ok(p) => p,
        Err(st) => return Reply::err(st),
    };
    let _guard = ctx.mutate_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !local.is_file() {
        return Reply::err(if local.is_dir() {
            STATUS_ACCESS_DENIED
        } else {
            STATUS_OBJECT_NAME_NOT_FOUND
        });
    }
    if conn.has_open_handle(&local) {
        return Reply::err(STATUS_SHARING_VIOLATION);
    }
    match fs::remove_file(&local) {
        Ok(()) => {
            ctx.emit(SmbEvent::files(
                EventLevel::Info,
                Some(conn.peer.ip()),
                Some("DELETE"),
                Some(first.clone()),
                format!("Archivo eliminado por cliente: {}.", first),
                Some("OK"),
            ));
            Reply::ok(Vec::new(), Vec::new())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Reply::err(STATUS_OBJECT_NAME_NOT_FOUND)
        }
        Err(_) => Reply::err(STATUS_ACCESS_DENIED),
    }
}

fn h_delete_directory(ctx: &ServerContext, conn: &ConnState, req: &SmbRequest<'_>) -> Reply {
    let names = parse_buffer_names(req.data);
    let Some(first) = names.first() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    let local = match writable_target(ctx, conn, req.tid, first) {
        Ok(p) => p,
        Err(st) => return Reply::err(st),
    };
    let _guard = ctx.mutate_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !local.is_dir() {
        return Reply::err(if local.exists() {
            STATUS_ACCESS_DENIED
        } else {
            STATUS_OBJECT_NAME_NOT_FOUND
        });
    }
    if conn.has_open_handle(&local) {
        return Reply::err(STATUS_SHARING_VIOLATION);
    }
    match fs::remove_dir(&local) {
        Ok(()) => {
            ctx.emit(SmbEvent::files(
                EventLevel::Info,
                Some(conn.peer.ip()),
                Some("DELETE_DIRECTORY"),
                Some(first.clone()),
                format!("Carpeta eliminada: {}.", first),
                Some("OK"),
            ));
            Reply::ok(Vec::new(), Vec::new())
        }
        Err(_) => Reply::err(STATUS_ACCESS_DENIED),
    }
}

fn h_rename(ctx: &ServerContext, conn: &ConnState, req: &SmbRequest<'_>) -> Reply {
    let names = parse_buffer_names(req.data);
    if names.len() < 2 {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let old = match writable_target(ctx, conn, req.tid, &names[0]) {
        Ok(p) => p,
        Err(st) => return Reply::err(st),
    };
    let new = match writable_target(ctx, conn, req.tid, &names[1]) {
        Ok(p) => p,
        Err(st) => return Reply::err(st),
    };
    let _guard = ctx.mutate_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !old.exists() {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let same = crate::share::paths_equal_ci(&old, &new);
    if new.exists() && !same {
        return Reply::err(STATUS_OBJECT_NAME_COLLISION);
    }
    if !new.parent().map(|p| p.is_dir()).unwrap_or(false) {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    if conn.has_open_handle(&old) {
        return Reply::err(STATUS_SHARING_VIOLATION);
    }
    match fs::rename(&old, &new) {
        Ok(()) => {
            ctx.emit(SmbEvent::files(
                EventLevel::Info,
                Some(conn.peer.ip()),
                Some("RENAME"),
                Some(names[1].clone()),
                format!("Renombrado '{}' -> '{}'.", names[0], names[1]),
                Some("OK"),
            ));
            Reply::ok(Vec::new(), Vec::new())
        }
        Err(_) => Reply::err(STATUS_ACCESS_DENIED),
    }
}

// ---------------------------------------------------------------------------
// 0x32 SMB_COM_TRANS2 (FIND_FIRST2, FIND_NEXT2, QUERY_PATH_INFORMATION)
// ---------------------------------------------------------------------------
fn parse_trans2<'a>(req: &'a SmbRequest<'a>) -> Option<(u16, &'a [u8], &'a [u8])> {
    let p = req.params;
    if p.len() < 28 {
        return None;
    }
    let param_count = read_u16_le(p, 18)? as usize;
    let param_off = read_u16_le(p, 20)? as usize;
    let data_count = read_u16_le(p, 22)? as usize;
    let data_off = read_u16_le(p, 24)? as usize;
    let setup_count = p[26];
    let setup = if setup_count >= 1 && p.len() >= 30 {
        read_u16_le(p, 28)?
    } else {
        0
    };
    let t_params = req
        .raw
        .get(param_off..param_off.saturating_add(param_count).min(req.raw.len()))
        .unwrap_or(&[]);
    let t_data = req
        .raw
        .get(data_off..data_off.saturating_add(data_count).min(req.raw.len()))
        .unwrap_or(&[]);
    Some((setup, t_params, t_data))
}

fn build_trans2_reply(t_params: &[u8], t_data: &[u8]) -> Reply {
    // 32 header + 1 wc + 20 (10 words) + 2 bc = 55
    let base = 55usize;
    let param_off = (base + 3) & !3;
    let pad1 = param_off - base;
    let data_start = param_off + t_params.len();
    let data_off = (data_start + 3) & !3;
    let pad2 = data_off - data_start;

    let mut params = Vec::with_capacity(20);
    params.extend_from_slice(&(t_params.len() as u16).to_le_bytes()); // TotalParameterCount
    params.extend_from_slice(&(t_data.len() as u16).to_le_bytes()); // TotalDataCount
    params.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    params.extend_from_slice(&(t_params.len() as u16).to_le_bytes()); // ParameterCount
    params.extend_from_slice(&(param_off as u16).to_le_bytes()); // ParameterOffset
    params.extend_from_slice(&0u16.to_le_bytes()); // ParameterDisplacement
    params.extend_from_slice(&(t_data.len() as u16).to_le_bytes()); // DataCount
    params.extend_from_slice(&(data_off as u16).to_le_bytes()); // DataOffset
    params.extend_from_slice(&0u16.to_le_bytes()); // DataDisplacement
    params.push(0); // SetupCount
    params.push(0); // Reserved2
    debug_assert_eq!(params.len(), 20);

    let mut body = Vec::with_capacity(pad1 + t_params.len() + pad2 + t_data.len());
    body.resize(pad1, 0);
    body.extend_from_slice(t_params);
    body.resize(body.len() + pad2, 0);
    body.extend_from_slice(t_data);

    Reply::ok(params, body)
}

fn list_dir_entries(local: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for ent in fs::read_dir(local)?.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        items.push((name, ent.path()));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));

    let mut result = Vec::with_capacity(items.len() + 2);
    result.push((".".to_string(), local.to_path_buf()));
    result.push(("..".to_string(), local.to_path_buf()));
    result.extend(items);
    Ok(result)
}

fn encode_dir_entry_104(name: &str, local_path: &Path) -> Vec<u8> {
    let (is_dir, size, ft) = match fs::metadata(local_path) {
        Ok(meta) => {
            let d = meta.is_dir();
            let s = if d { 0 } else { meta.len() };
            let t = meta
                .modified()
                .map(system_time_to_filetime)
                .unwrap_or(0);
            (d, s, t)
        }
        Err(_) => (name == "." || name == "..", 0, 0),
    };

    let nb: Vec<u8> = name.bytes().filter(|&b| b < 0x80).collect();
    let mut rec = Vec::with_capacity(94 + nb.len());
    rec.extend_from_slice(&0u32.to_le_bytes()); // NextEntryOffset
    rec.extend_from_slice(&0u32.to_le_bytes()); // FileIndex
    rec.extend_from_slice(&ft.to_le_bytes()); // CreationTime
    rec.extend_from_slice(&ft.to_le_bytes()); // LastAccessTime
    rec.extend_from_slice(&ft.to_le_bytes()); // LastWriteTime
    rec.extend_from_slice(&ft.to_le_bytes()); // ChangeTime
    rec.extend_from_slice(&size.to_le_bytes()); // EndOfFile
    rec.extend_from_slice(&size.to_le_bytes()); // AllocationSize
    rec.extend_from_slice(
        &(if is_dir { ATTR_DIRECTORY } else { ATTR_NORMAL }).to_le_bytes(),
    ); // ExtFileAttributes
    rec.extend_from_slice(&(nb.len() as u32).to_le_bytes()); // FileNameLength
    rec.extend_from_slice(&0u32.to_le_bytes()); // EaSize
    rec.push(0); // ShortNameLength
    rec.push(0); // Reserved
    rec.extend_from_slice(&[0u8; 24]); // ShortName
    debug_assert_eq!(rec.len(), 94);
    rec.extend_from_slice(&nb);
    rec
}

fn build_find_batch(
    req: &SmbRequest<'_>,
    entries: &[(String, PathBuf)],
    cursor: usize,
    want: usize,
) -> (Vec<u8>, usize) {
    let client_max = read_u16_le(req.params, 6)
        .map(|v| v as usize)
        .unwrap_or(FIND_BATCH_MAX);
    let max_data = client_max.min(FIND_BATCH_MAX);

    let mut data: Vec<u8> = Vec::new();
    let mut count = 0usize;
    let mut last_start = 0usize;
    let end_idx = (cursor + want.max(1)).min(entries.len());

    for (name, lp) in &entries[cursor..end_idx] {
        let rec = encode_dir_entry_104(name, lp);
        let start = (data.len() + 7) & !7;
        if count > 0 && start + rec.len() > max_data {
            break;
        }
        if count > 0 {
            data.resize(start, 0);
            let delta = (start - last_start) as u32;
            data[last_start..last_start + 4].copy_from_slice(&delta.to_le_bytes());
        }
        last_start = start;
        data.extend_from_slice(&rec);
        count += 1;
    }

    (data, count)
}

fn h_trans2(ctx: &ServerContext, conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    let Some((setup, t_params, _t_data)) = parse_trans2(req) else {
        return Reply::err(STATUS_ACCESS_DENIED);
    };

    match setup {
        TRANS2_FIND_FIRST2 => h_trans2_find_first2(ctx, conn, req, t_params),
        TRANS2_FIND_NEXT2 => h_trans2_find_next2(conn, req, t_params),
        TRANS2_QUERY_PATH_INFORMATION => h_trans2_query_path(conn, req.tid, t_params),
        _ => Reply::err(STATUS_NOT_IMPLEMENTED),
    }
}

fn h_trans2_find_first2(
    ctx: &ServerContext,
    conn: &mut ConnState,
    req: &SmbRequest<'_>,
    t_params: &[u8],
) -> Reply {
    if t_params.len() < 12 {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let want = read_u16_le(t_params, 2).unwrap_or(1) as usize;
    let pattern = decode_ascii_z(&t_params[12..]);
    let Some(sh) = conn.share_for_tid(req.tid).cloned() else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };

    let mut dirpath = pattern.replace('/', "\\");
    if let Some(stripped) = dirpath.strip_suffix("\\*") {
        dirpath = stripped.to_string();
    } else if let Some(stripped) = dirpath.strip_suffix('*') {
        dirpath = stripped.to_string();
    }
    let query = if dirpath.is_empty() { "\\" } else { &dirpath };
    let Some(local) = sh.resolve(query) else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    if !local.is_dir() {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }

    let entries = match list_dir_entries(&local) {
        Ok(e) => e,
        Err(_) => return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND),
    };

    let sid = conn.alloc_sid();
    let (rd, count) = build_find_batch(req, &entries, 0, want);
    let eos: u16 = if count == entries.len() { 1 } else { 0 };
    let total_entries = entries.len();
    conn.searches.insert(
        sid,
        SearchState {
            entries,
            cursor: count,
        },
    );

    let rel = sh.display_relative(&local);
    ctx.emit(SmbEvent::files(
        EventLevel::Info,
        Some(conn.peer.ip()),
        Some("FIND_FIRST2"),
        Some(rel.clone()),
        format!(
            "Listado de carpeta '{}' ({} elementos).",
            rel,
            total_entries.saturating_sub(2)
        ),
        Some("OK"),
    ));

    // FIND_FIRST2 response params: SID(2), SearchCount(2), EndOfSearch(2), EAErrOff(2), LastNameOff(2)
    let mut rp = Vec::with_capacity(10);
    rp.extend_from_slice(&sid.to_le_bytes());
    rp.extend_from_slice(&(count as u16).to_le_bytes());
    rp.extend_from_slice(&eos.to_le_bytes());
    rp.extend_from_slice(&0u16.to_le_bytes());
    rp.extend_from_slice(&0u16.to_le_bytes());
    build_trans2_reply(&rp, &rd)
}

fn h_trans2_find_next2(conn: &mut ConnState, req: &SmbRequest<'_>, t_params: &[u8]) -> Reply {
    if t_params.len() < 4 {
        let rp = [0u8, 0, 1, 0, 0, 0, 0, 0];
        return build_trans2_reply(&rp, &[]);
    }
    let sid = read_u16_le(t_params, 0).unwrap_or(0);
    let want = read_u16_le(t_params, 2).unwrap_or(1) as usize;

    let Some(state) = conn.searches.get_mut(&sid) else {
        let rp = [0u8, 0, 1, 0, 0, 0, 0, 0];
        return build_trans2_reply(&rp, &[]);
    };

    if state.cursor >= state.entries.len() {
        conn.searches.remove(&sid);
        let rp = [0u8, 0, 1, 0, 0, 0, 0, 0];
        return build_trans2_reply(&rp, &[]);
    }

    let (rd, count) = build_find_batch(req, &state.entries, state.cursor, want);
    state.cursor += count;
    let eos: u16 = if state.cursor >= state.entries.len() {
        1
    } else {
        0
    };

    // FIND_NEXT2 response params: SearchCount(2), EndOfSearch(2), EAErrOff(2), LastNameOff(2)
    let mut rp = Vec::with_capacity(8);
    rp.extend_from_slice(&(count as u16).to_le_bytes());
    rp.extend_from_slice(&eos.to_le_bytes());
    rp.extend_from_slice(&0u16.to_le_bytes());
    rp.extend_from_slice(&0u16.to_le_bytes());
    build_trans2_reply(&rp, &rd)
}

fn h_find_close2(conn: &mut ConnState, req: &SmbRequest<'_>) -> Reply {
    if let Some(sid) = read_u16_le(req.params, 0) {
        conn.searches.remove(&sid);
    }
    Reply::ok(Vec::new(), Vec::new())
}

fn h_trans2_query_path(conn: &ConnState, tid: u16, t_params: &[u8]) -> Reply {
    if t_params.len() < 6 {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    let level = read_u16_le(t_params, 0).unwrap_or(SMB_QUERY_FILE_BASIC_INFO);
    let name = decode_ascii_z(&t_params[6..]);

    let Some(sh) = conn.share_for_tid(tid) else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };

    let query = if name.is_empty() { "\\" } else { &name };
    let Some(local) = sh.resolve(query) else {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    };
    if !local.exists() {
        return Reply::err(STATUS_OBJECT_NAME_NOT_FOUND);
    }

    let (is_dir, size, ft) = match fs::metadata(&local) {
        Ok(meta) => {
            let d = meta.is_dir();
            let s = if d { 0 } else { meta.len() };
            let t = meta
                .modified()
                .map(system_time_to_filetime)
                .unwrap_or(0);
            (d, s, t)
        }
        Err(_) => (local.is_dir(), 0, 0),
    };

    let mut rd = Vec::new();
    if level == SMB_QUERY_FILE_STANDARD_INFO {
        // <QQIBBH (22 bytes)
        rd.extend_from_slice(&size.to_le_bytes()); // AllocationSize
        rd.extend_from_slice(&size.to_le_bytes()); // EndOfFile
        rd.extend_from_slice(&0u32.to_le_bytes()); // NumberOfLinks
        rd.push(0); // DeletePending
        rd.push(if is_dir { 1 } else { 0 }); // Directory
        rd.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    } else {
        // SMB_QUERY_FILE_BASIC_INFO: <qqqqII (40 bytes)
        rd.extend_from_slice(&ft.to_le_bytes());
        rd.extend_from_slice(&ft.to_le_bytes());
        rd.extend_from_slice(&ft.to_le_bytes());
        rd.extend_from_slice(&ft.to_le_bytes());
        rd.extend_from_slice(&(if is_dir { ATTR_DIRECTORY } else { ATTR_NORMAL }).to_le_bytes());
        rd.extend_from_slice(&0u32.to_le_bytes());
    }

    build_trans2_reply(&[], &rd)
}

// ---------------------------------------------------------------------------
// 0x25 SMB_COM_TRANSACTION (RAP NetShareEnum level 1 for empty Share field)
// ---------------------------------------------------------------------------
fn h_transaction(ctx: &ServerContext) -> Reply {
    // 1 share: 20-byte level-1 record + NUL comment
    let mut name13 = [0u8; 13];
    let bytes: Vec<u8> = ctx.share.name.bytes().filter(|&b| b < 0x80).take(13).collect();
    name13[..bytes.len()].copy_from_slice(&bytes);

    let comment_off: u32 = 20;
    let mut data = Vec::with_capacity(21);
    data.extend_from_slice(&name13);
    data.push(0); // pad
    data.extend_from_slice(&0u16.to_le_bytes()); // STYPE_DISKTREE = 0
    data.extend_from_slice(&comment_off.to_le_bytes());
    data.push(0); // empty NUL comment

    // RAP response params: Status(0), Converter(0), EntryCount(1), AvailableEntries(1)
    let mut rparams = Vec::with_capacity(8);
    rparams.extend_from_slice(&0u16.to_le_bytes());
    rparams.extend_from_slice(&0u16.to_le_bytes());
    rparams.extend_from_slice(&1u16.to_le_bytes());
    rparams.extend_from_slice(&1u16.to_le_bytes());

    build_trans2_reply(&rparams, &data)
}
