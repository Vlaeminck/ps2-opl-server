use std::fs::Metadata;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Local, Timelike};

// UDPFS message types
pub const MSG_OPEN_REQ: u8 = 0x10;
pub const MSG_OPEN_REPLY: u8 = 0x11;
pub const MSG_CLOSE_REQ: u8 = 0x12;
pub const MSG_CLOSE_REPLY: u8 = 0x13;
pub const MSG_READ_REQ: u8 = 0x14;
pub const MSG_WRITE_REQ: u8 = 0x16;
pub const MSG_WRITE_DATA: u8 = 0x17;
pub const MSG_WRITE_DONE: u8 = 0x18;
pub const MSG_LSEEK_REQ: u8 = 0x1A;
pub const MSG_LSEEK_REPLY: u8 = 0x1B;
pub const MSG_DREAD_REQ: u8 = 0x1C;
pub const MSG_DREAD_REPLY: u8 = 0x1D;
pub const MSG_GETSTAT_REQ: u8 = 0x1E;
pub const MSG_GETSTAT_REPLY: u8 = 0x1F;
pub const MSG_MKDIR_REQ: u8 = 0x20;
pub const MSG_REMOVE_REQ: u8 = 0x22;
pub const MSG_RMDIR_REQ: u8 = 0x24;
pub const MSG_RESULT_REPLY: u8 = 0x26;
pub const MSG_BREAD_REQ: u8 = 0x28;
pub const MSG_BWRITE_REQ: u8 = 0x2A;

// PS2 iox_stat_t mode flags
pub const FIO_S_IFDIR: u32 = 0x1000;
pub const FIO_S_IFREG: u32 = 0x2000;

// PS2 open flags
pub const PS2_O_RDONLY: u16 = 0x0001;
pub const PS2_O_WRONLY: u16 = 0x0002;
pub const PS2_O_RDWR: u16 = 0x0003;
pub const PS2_O_APPEND: u16 = 0x0100;
pub const PS2_O_CREAT: u16 = 0x0200;
pub const PS2_O_TRUNC: u16 = 0x0400;

// Negated POSIX errno values expected by PS2 IOP
pub const ERR_ENOENT: i32 = -2;
pub const ERR_EIO: i32 = -5;
pub const ERR_EBADF: i32 = -9;
pub const ERR_EACCES: i32 = -13;
pub const ERR_EEXIST: i32 = -17;
pub const ERR_EINVAL: i32 = -22;
pub const ERR_EMFILE: i32 = -24;

pub const SECTOR_SIZE: u64 = 512;
pub const UDPFS_MAX_READ: usize = 64 * 1024;
pub const MAX_HANDLES: usize = 64;

#[derive(Debug, Clone, Copy, Default)]
pub struct Ps2Stat {
    pub mode: u32,
    pub attr: u32,
    pub size: u32,
    pub hisize: u32,
    pub ctime: [u8; 8],
    pub atime: [u8; 8],
    pub mtime: [u8; 8],
}

impl Ps2Stat {
    pub fn from_metadata(meta: &Metadata) -> Self {
        let is_dir = meta.is_dir();
        let size = if is_dir { 0u64 } else { meta.len() };
        let ctime = meta.created().map(encode_ps2_time).unwrap_or([0; 8]);
        let atime = meta.accessed().map(encode_ps2_time).unwrap_or([0; 8]);
        let mtime = meta.modified().map(encode_ps2_time).unwrap_or([0; 8]);
        Self {
            mode: if is_dir { FIO_S_IFDIR } else { FIO_S_IFREG },
            attr: 0,
            size: (size & 0xFFFF_FFFF) as u32,
            hisize: (size >> 32) as u32,
            ctime,
            atime,
            mtime,
        }
    }
}

/// Encode SystemTime to PS2 `iox_stat_t` 8-byte format (`<BBBBBBH`).
pub fn encode_ps2_time(st: SystemTime) -> [u8; 8] {
    let dt: DateTime<Local> = st.into();
    let yr = (dt.year().clamp(0, 65535) as u16).to_le_bytes();
    [
        0,
        dt.second() as u8,
        dt.minute() as u8,
        dt.hour() as u8,
        dt.day() as u8,
        dt.month() as u8,
        yr[0],
        yr[1],
    ]
}

pub fn io_err_to_errno(err: &std::io::Error) -> i32 {
    use std::io::ErrorKind;
    match err.kind() {
        ErrorKind::NotFound => ERR_ENOENT,
        ErrorKind::PermissionDenied => ERR_EACCES,
        ErrorKind::AlreadyExists => ERR_EEXIST,
        ErrorKind::InvalidInput => ERR_EINVAL,
        _ => ERR_EIO,
    }
}

pub fn decode_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub fn pack_open_reply(handle: i32, stat: Ps2Stat) -> Vec<u8> {
    let mut out = Vec::with_capacity(36);
    out.extend_from_slice(&[MSG_OPEN_REPLY, 0, 0, 0]);
    out.extend_from_slice(&handle.to_le_bytes());
    out.extend_from_slice(&stat.mode.to_le_bytes());
    out.extend_from_slice(&stat.size.to_le_bytes());
    out.extend_from_slice(&stat.hisize.to_le_bytes());
    out.extend_from_slice(&stat.ctime);
    out.extend_from_slice(&stat.mtime);
    debug_assert_eq!(out.len(), 36);
    out
}

pub fn pack_close_reply(result: i32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = MSG_CLOSE_REPLY;
    out[4..8].copy_from_slice(&result.to_le_bytes());
    out
}

pub fn pack_result_reply(result: i32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = MSG_RESULT_REPLY;
    out[4..8].copy_from_slice(&result.to_le_bytes());
    out
}

pub fn pack_write_done(result: i32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = MSG_WRITE_DONE;
    out[4..8].copy_from_slice(&result.to_le_bytes());
    out
}

pub fn pack_lseek_reply(pos_or_err: i64) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[0] = MSG_LSEEK_REPLY;
    if pos_or_err < 0 {
        out[4..8].copy_from_slice(&(pos_or_err as i32).to_le_bytes());
        out[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    } else {
        let u = pos_or_err as u64;
        out[4..8].copy_from_slice(&((u & 0xFFFF_FFFF) as u32).to_le_bytes());
        out[8..12].copy_from_slice(&((u >> 32) as u32).to_le_bytes());
    }
    out
}

pub fn pack_dread_reply(result: i32, name: Option<&str>, stat: Ps2Stat) -> Vec<u8> {
    let name_bytes = name.unwrap_or("").as_bytes();
    let name_len = name_bytes.len().min(u16::MAX as usize) as u16;
    let mut out = Vec::with_capacity(48 + name_bytes.len() + 4);
    out.push(MSG_DREAD_REPLY);
    out.push(0);
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&result.to_le_bytes());
    out.extend_from_slice(&stat.mode.to_le_bytes());
    out.extend_from_slice(&stat.attr.to_le_bytes());
    out.extend_from_slice(&stat.size.to_le_bytes());
    out.extend_from_slice(&stat.hisize.to_le_bytes());
    out.extend_from_slice(&stat.ctime);
    out.extend_from_slice(&stat.atime);
    out.extend_from_slice(&stat.mtime);
    debug_assert_eq!(out.len(), 48);

    if result > 0 {
        out.extend_from_slice(name_bytes);
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    out
}

pub fn pack_getstat_reply(result: i32, stat: Ps2Stat) -> [u8; 48] {
    let mut out = [0u8; 48];
    out[0] = MSG_GETSTAT_REPLY;
    out[4..8].copy_from_slice(&result.to_le_bytes());
    out[8..12].copy_from_slice(&stat.mode.to_le_bytes());
    out[12..16].copy_from_slice(&stat.attr.to_le_bytes());
    out[16..20].copy_from_slice(&stat.size.to_le_bytes());
    out[20..24].copy_from_slice(&stat.hisize.to_le_bytes());
    out[24..32].copy_from_slice(&stat.ctime);
    out[32..40].copy_from_slice(&stat.atime);
    out[40..48].copy_from_slice(&stat.mtime);
    out
}
