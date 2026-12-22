use std::io::{self, Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// SMB1 / CIFS wire constants (all little-endian except the 4-byte NetBIOS hdr)
// Verified against MS-CIFS, Open-PS2-Loader cdvdman/smb.h, ps2sdk smbman,
// and NathanNeurotic/PS2-Servers smbv1_server/smbserver_opl.py.
// ---------------------------------------------------------------------------

pub const SMB_MAGIC: [u8; 4] = [0xFF, b'S', b'M', b'B'];
pub const SMB2_MAGIC: [u8; 4] = [0xFE, b'S', b'M', b'B'];

// Commands
pub const SMB_COM_CREATE_DIRECTORY: u8 = 0x00;
pub const SMB_COM_DELETE_DIRECTORY: u8 = 0x01;
pub const SMB_COM_CLOSE: u8 = 0x04;
pub const SMB_COM_FLUSH: u8 = 0x05;
pub const SMB_COM_DELETE: u8 = 0x06;
pub const SMB_COM_RENAME: u8 = 0x07;
pub const SMB_COM_CHECK_DIRECTORY: u8 = 0x10;
pub const SMB_COM_TRANSACTION: u8 = 0x25;
pub const SMB_COM_ECHO: u8 = 0x2B;
pub const SMB_COM_OPEN_ANDX: u8 = 0x2D;
pub const SMB_COM_READ_ANDX: u8 = 0x2E;
pub const SMB_COM_WRITE_ANDX: u8 = 0x2F;
pub const SMB_COM_TRANS2: u8 = 0x32;
pub const SMB_COM_FIND_CLOSE2: u8 = 0x34;
pub const SMB_COM_TREE_DISCONNECT: u8 = 0x71;
pub const SMB_COM_NEGOTIATE: u8 = 0x72;
pub const SMB_COM_SESSION_SETUP_ANDX: u8 = 0x73;
pub const SMB_COM_LOGOFF_ANDX: u8 = 0x74;
pub const SMB_COM_TREE_CONNECT_ANDX: u8 = 0x75;
pub const SMB_COM_QUERY_INFORMATION_DISK: u8 = 0x80;
pub const SMB_COM_NT_CREATE_ANDX: u8 = 0xA2;
pub const SMB_COM_NONE: u8 = 0xFF;

// NTSTATUS codes (only values whose bits 8..15 are zero so OPL's lossy
// Eclass | (Ecode << 16) reconstruction is exact)
pub const STATUS_SUCCESS: u32 = 0x0000_0000;
pub const STATUS_NOT_IMPLEMENTED: u32 = 0xC000_0002;
pub const STATUS_ACCESS_DENIED: u32 = 0xC000_0022;
pub const STATUS_OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
pub const STATUS_OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
pub const STATUS_SHARING_VIOLATION: u32 = 0xC000_0043;
pub const STATUS_LOGON_FAILURE: u32 = 0xC000_006D;

// NEGOTIATE capabilities — CAP_UNICODE (0x0004) deliberately OFF so all wire
// strings remain single-byte ASCII/OEM as expected by OPL smbman/cdvdman.
pub const CAP_LARGE_FILES: u32 = 0x0000_0008;
pub const CAP_NT_SMBS: u32 = 0x0000_0010;
pub const CAP_STATUS32: u32 = 0x0000_0040;
pub const CAP_LARGE_READX: u32 = 0x0000_4000;
pub const SERVER_CAPS: u32 = CAP_NT_SMBS | CAP_STATUS32 | CAP_LARGE_FILES | CAP_LARGE_READX;

// Header flags: SERVER_TO_REDIR and KNOWS_LONG_NAMES | 32BIT_STATUS (NO Unicode 0x8000)
pub const FLAGS1_REPLY: u8 = 0x80;
pub const FLAGS2_REPLY: u16 = 0x4001;

// Extended file attributes
pub const ATTR_NORMAL: u32 = 0x80;
pub const ATTR_DIRECTORY: u32 = 0x10;

// NT_CREATE_ANDX CreateDisposition values
pub const FILE_SUPERSEDE: u32 = 0x0000_0000;
pub const FILE_OPEN: u32 = 0x0000_0001;
pub const FILE_CREATE: u32 = 0x0000_0002;
pub const FILE_OPEN_IF: u32 = 0x0000_0003;
pub const FILE_OVERWRITE: u32 = 0x0000_0004;
pub const FILE_OVERWRITE_IF: u32 = 0x0000_0005;

// NT_CREATE_ANDX CreateAction response values
pub const FILE_SUPERSEDED: u32 = 0x0000_0000;
pub const FILE_OPENED: u32 = 0x0000_0001;
pub const FILE_CREATED: u32 = 0x0000_0002;
pub const FILE_OVERWRITTEN: u32 = 0x0000_0003;

// CreateOptions bits
pub const FILE_DIRECTORY_FILE: u32 = 0x0000_0001;

// TRANS2 subcommands
pub const TRANS2_FIND_FIRST2: u16 = 0x0001;
pub const TRANS2_FIND_NEXT2: u16 = 0x0002;
pub const TRANS2_QUERY_PATH_INFORMATION: u16 = 0x0005;

// Info levels
pub const SMB_QUERY_FILE_BASIC_INFO: u16 = 0x0101;
pub const SMB_QUERY_FILE_STANDARD_INFO: u16 = 0x0102;
pub const SMB_FIND_FILE_BOTH_DIRECTORY_INFO: u16 = 0x0104;

// Max directory data per FIND reply: stays safely inside PS2 IOP 4 KiB recv buffer
pub const FIND_BATCH_MAX: usize = 2048;

// Hard safety cap on incoming SMB1 frame length (256 KiB)
pub const MAX_INCOMING_FRAME: usize = 256 * 1024;

// READ_ANDX DataOffset == sizeof(ReadAndXResponse_t): 32 hdr + 1 wc + 24 params + 2 bc
pub const READ_ANDX_DATA_OFFSET: u16 = 59;

/// Windows FILETIME: 100-nanosecond ticks since 1601-01-01 00:00:00 UTC.
pub fn system_time_to_filetime(t: SystemTime) -> i64 {
    const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;
    match t.duration_since(UNIX_EPOCH) {
        Ok(dur) => {
            let ticks = dur
                .as_secs()
                .saturating_mul(10_000_000)
                .saturating_add((dur.subsec_nanos() / 100) as u64)
                .saturating_add(EPOCH_DIFF_100NS);
            ticks as i64
        }
        Err(_) => 0,
    }
}

pub fn cmd_name(cmd: u8) -> &'static str {
    match cmd {
        SMB_COM_CREATE_DIRECTORY => "CREATE_DIRECTORY",
        SMB_COM_DELETE_DIRECTORY => "DELETE_DIRECTORY",
        SMB_COM_CLOSE => "CLOSE",
        SMB_COM_FLUSH => "FLUSH",
        SMB_COM_DELETE => "DELETE",
        SMB_COM_RENAME => "RENAME",
        SMB_COM_CHECK_DIRECTORY => "CHECK_DIRECTORY",
        SMB_COM_TRANSACTION => "TRANSACTION",
        SMB_COM_ECHO => "ECHO",
        SMB_COM_OPEN_ANDX => "OPEN_ANDX",
        SMB_COM_READ_ANDX => "READ_ANDX",
        SMB_COM_WRITE_ANDX => "WRITE_ANDX",
        SMB_COM_TRANS2 => "TRANSACTION2",
        SMB_COM_FIND_CLOSE2 => "FIND_CLOSE2",
        SMB_COM_TREE_DISCONNECT => "TREE_DISCONNECT",
        SMB_COM_NEGOTIATE => "NEGOTIATE",
        SMB_COM_SESSION_SETUP_ANDX => "SESSION_SETUP_ANDX",
        SMB_COM_LOGOFF_ANDX => "LOGOFF_ANDX",
        SMB_COM_TREE_CONNECT_ANDX => "TREE_CONNECT_ANDX",
        SMB_COM_QUERY_INFORMATION_DISK => "QUERY_INFORMATION_DISK",
        SMB_COM_NT_CREATE_ANDX => "NT_CREATE_ANDX",
        _ => "UNKNOWN",
    }
}

/// Fixed 32-byte SMB1 response header (little-endian).
pub fn pack_header(cmd: u8, status: u32, tid: u16, pid: u16, uid: u16, mid: u16) -> [u8; 32] {
    let mut h = [0u8; 32];
    h[0..4].copy_from_slice(&SMB_MAGIC);
    h[4] = cmd;
    h[5] = (status & 0xFF) as u8;
    h[6] = 0;
    h[7..9].copy_from_slice(&(((status >> 16) & 0xFFFF) as u16).to_le_bytes());
    h[9] = FLAGS1_REPLY;
    h[10..12].copy_from_slice(&FLAGS2_REPLY.to_le_bytes());
    // bytes 12..24 reserved / security features = 0
    h[24..26].copy_from_slice(&tid.to_le_bytes());
    h[26..28].copy_from_slice(&pid.to_le_bytes());
    h[28..30].copy_from_slice(&uid.to_le_bytes());
    h[30..32].copy_from_slice(&mid.to_le_bytes());
    h
}

/// Result of reading one NetBIOS-over-TCP direct session frame.
#[derive(Debug, PartialEq, Eq)]
pub enum RecvFrame {
    Eof,
    KeepAlive,
    Message,
}

/// Read one NetBIOS direct-TCP frame into `buf`.
pub fn recv_frame<R: Read>(reader: &mut R, buf: &mut Vec<u8>) -> io::Result<RecvFrame> {
    let mut hdr = [0u8; 4];
    if !read_exact_or_eof(reader, &mut hdr)? {
        return Ok(RecvFrame::Eof);
    }

    let length = ((hdr[1] as usize) << 16) | ((hdr[2] as usize) << 8) | (hdr[3] as usize);
    if length > MAX_INCOMING_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("SMB frame length {} exceeds safety limit {}", length, MAX_INCOMING_FRAME),
        ));
    }

    if hdr[0] != 0x00 {
        if length > 0 {
            buf.resize(length, 0);
            if !read_exact_or_eof(reader, buf)? {
                return Ok(RecvFrame::Eof);
            }
        }
        buf.clear();
        return Ok(RecvFrame::KeepAlive);
    }

    if length == 0 {
        buf.clear();
        return Ok(RecvFrame::KeepAlive);
    }

    buf.resize(length, 0);
    if !read_exact_or_eof(reader, buf)? {
        return Ok(RecvFrame::Eof);
    }
    Ok(RecvFrame::Message)
}

fn read_exact_or_eof<R: Read>(reader: &mut R, mut dst: &mut [u8]) -> io::Result<bool> {
    let total = dst.len();
    let mut got = 0usize;
    while !dst.is_empty() {
        match reader.read(dst) {
            Ok(0) => {
                return if got == 0 {
                    Ok(false)
                } else {
                    // Peer disconnected mid-frame -> treat cleanly as EOF
                    let _ = total;
                    Ok(false)
                };
            }
            Ok(n) => {
                got += n;
                dst = &mut dst[n..];
            }
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// Serialize a full NetBIOS + SMB1 response into `send_buf` and write it in a single call.
pub fn send_smb_reply<W: Write>(
    writer: &mut W,
    send_buf: &mut Vec<u8>,
    header: &[u8; 32],
    params: &[u8],
    data: &[u8],
) -> io::Result<()> {
    debug_assert_eq!(params.len() % 2, 0, "SMB params must be 16-bit word aligned");
    let smb_len = 32 + 1 + params.len() + 2 + data.len();
    send_buf.clear();
    send_buf.reserve(4 + smb_len);

    // 4-byte NetBIOS direct-TCP header (big-endian length)
    send_buf.push(0x00);
    send_buf.push(((smb_len >> 16) & 0xFF) as u8);
    send_buf.push(((smb_len >> 8) & 0xFF) as u8);
    send_buf.push((smb_len & 0xFF) as u8);

    // 32-byte SMB header
    send_buf.extend_from_slice(header);
    // WordCount + Params
    send_buf.push((params.len() / 2) as u8);
    send_buf.extend_from_slice(params);
    // ByteCount + Data
    send_buf.extend_from_slice(&(data.len() as u16).to_le_bytes());
    send_buf.extend_from_slice(data);

    writer.write_all(send_buf)
}

/// Zero-copy view of a parsed SMB1 request.
#[derive(Debug)]
pub struct SmbRequest<'a> {
    pub raw: &'a [u8],
    pub cmd: u8,
    pub tid: u16,
    pub pid: u16,
    pub uid: u16,
    pub mid: u16,
    pub word_count: u8,
    pub params: &'a [u8],
    pub data: &'a [u8],
}

impl<'a> SmbRequest<'a> {
    pub fn parse(msg: &'a [u8]) -> Option<Self> {
        if msg.len() < 33 || msg[0..4] != SMB_MAGIC {
            return None;
        }
        let cmd = msg[4];
        let tid = read_u16_le(msg, 24)?;
        let pid = read_u16_le(msg, 26)?;
        let uid = read_u16_le(msg, 28)?;
        let mid = read_u16_le(msg, 30)?;
        let word_count = msg[32];
        let params_end = 33usize.checked_add((word_count as usize) * 2)?;
        if params_end > msg.len() {
            return None;
        }
        let params = &msg[33..params_end];
        let data = if params_end + 2 <= msg.len() {
            let bc = read_u16_le(msg, params_end)? as usize;
            let data_start = params_end + 2;
            let data_end = data_start.saturating_add(bc).min(msg.len());
            &msg[data_start..data_end]
        } else {
            &[]
        };

        Some(Self {
            raw: msg,
            cmd,
            tid,
            pid,
            uid,
            mid,
            word_count,
            params,
            data,
        })
    }
}

#[inline]
pub fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
pub fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub fn decode_ascii_z(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end]
        .iter()
        .filter(|&&b| b < 0x80)
        .map(|&b| b as char)
        .collect()
}
