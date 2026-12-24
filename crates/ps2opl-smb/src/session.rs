use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(windows)]
use std::os::windows::fs::{FileExt, OpenOptionsExt};

#[cfg(unix)]
use std::os::unix::fs::FileExt;

use crate::share::{path_is_inside, paths_equal_ci, Share};

#[cfg(windows)]
const WIN_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004; // READ | WRITE | DELETE
#[cfg(windows)]
const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;

/// Open file or directory handle associated with an SMB FID.
///
/// Uses unbuffered positional I/O (`seek_read` / `seek_write`) so VMC writes
/// from OPL `mcemu` are immediately visible to subsequent reads without stale
/// user-space read buffers, and without reopening the file on every page write.
pub struct OpenFile {
    pub path: PathBuf,
    pub display_path: String,
    pub is_dir: bool,
    pub size: u64,
    pub read_file: Option<File>,
    pub write_file: Option<File>,
    pub read_logged: bool,
}

impl OpenFile {
    pub fn open(path: PathBuf, display_path: String, is_dir: bool) -> io::Result<Self> {
        if is_dir {
            return Ok(Self {
                path,
                display_path,
                is_dir: true,
                size: 0,
                read_file: None,
                write_file: None,
                read_logged: false,
            });
        }

        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            opts.share_mode(WIN_SHARE_ALL);
            opts.custom_flags(FILE_FLAG_SEQUENTIAL_SCAN);
        }

        let file = opts.open(&path)?;
        let size = file.metadata()?.len();

        Ok(Self {
            path,
            display_path,
            is_dir: false,
            size,
            read_file: Some(file),
            write_file: None,
            read_logged: false,
        })
    }

    /// Positional unbuffered read (loops to avoid short reads before EOF).
    pub fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        let Some(ref f) = self.read_file else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
        };
        if dst.is_empty() {
            return Ok(0);
        }

        let mut total = 0usize;
        while total < dst.len() {
            let cur_off = offset.saturating_add(total as u64);
            #[cfg(windows)]
            let n = f.seek_read(&mut dst[total..], cur_off)?;
            #[cfg(unix)]
            let n = f.read_at(&mut dst[total..], cur_off)?;
            if n == 0 {
                break;
            }
            total += n;
        }
        Ok(total)
    }

    /// Positional write (lazily opens a shared read/write handle once per FID).
    pub fn write_at(&mut self, offset: u64, src: &[u8]) -> io::Result<usize> {
        if self.is_dir {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "cannot write to directory"));
        }
        if self.write_file.is_none() {
            let mut opts = OpenOptions::new();
            opts.read(true).write(true);
            #[cfg(windows)]
            opts.share_mode(WIN_SHARE_ALL);
            self.write_file = Some(opts.open(&self.path)?);
        }
        let f = self.write_file.as_ref().unwrap();
        let mut total = 0usize;
        while total < src.len() {
            let cur_off = offset.saturating_add(total as u64);
            #[cfg(windows)]
            let n = f.seek_write(&src[total..], cur_off)?;
            #[cfg(unix)]
            let n = f.write_at(&src[total..], cur_off)?;
            if n == 0 {
                break;
            }
            total += n;
        }
        let end_pos = offset.saturating_add(total as u64);
        if end_pos > self.size {
            self.size = end_pos;
        }
        Ok(total)
    }

    pub fn flush(&self) -> io::Result<()> {
        if let Some(ref f) = self.write_file {
            f.sync_data()?;
        }
        Ok(())
    }
}

pub enum TreeTarget {
    Share(Share),
    Ipc,
}

pub struct SearchState {
    pub entries: Vec<(String, PathBuf)>,
    pub cursor: usize,
}

/// Per-TCP-connection SMB1 session state.
pub struct ConnState {
    pub peer: SocketAddr,
    pub uid: u16,
    pub logged_on: bool,
    next_tid: u16,
    next_fid: u16,
    next_sid: u16,
    pub trees: HashMap<u16, TreeTarget>,
    pub files: HashMap<u16, OpenFile>,
    pub searches: HashMap<u16, SearchState>,
    pub recv_buf: Vec<u8>,
    pub send_buf: Vec<u8>,
    pub io_buf: Vec<u8>,
    pub started_at: Instant,
    pub requests: u64,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub errors: u64,
}

impl ConnState {
    pub fn new(peer: SocketAddr) -> Self {
        Self {
            peer,
            uid: 0,
            logged_on: false,
            next_tid: 1,
            next_fid: 0x1000,
            next_sid: 1,
            trees: HashMap::new(),
            files: HashMap::new(),
            searches: HashMap::new(),
            recv_buf: Vec::with_capacity(8192),
            send_buf: Vec::with_capacity(66 * 1024),
            io_buf: vec![0u8; 65536],
            started_at: Instant::now(),
            requests: 0,
            bytes_read: 0,
            bytes_written: 0,
            errors: 0,
        }
    }

    pub fn alloc_tid(&mut self) -> u16 {
        self.next_tid = self.next_tid.wrapping_add(1);
        if self.next_tid == 0 {
            self.next_tid = 1;
        }
        self.next_tid
    }

    pub fn alloc_fid(&mut self) -> u16 {
        self.next_fid = self.next_fid.wrapping_add(1);
        if self.next_fid == 0 {
            self.next_fid = 0x1000;
        }
        self.next_fid
    }

    pub fn alloc_sid(&mut self) -> u16 {
        self.next_sid = self.next_sid.wrapping_add(1);
        if self.next_sid == 0 {
            self.next_sid = 1;
        }
        self.next_sid
    }

    pub fn share_for_tid(&self, tid: u16) -> Option<&Share> {
        match self.trees.get(&tid) {
            Some(TreeTarget::Share(sh)) => Some(sh),
            _ => None,
        }
    }

    /// True if this connection has `target` (or any file beneath `target`) currently open.
    pub fn has_open_handle(&self, target: &Path) -> bool {
        self.files
            .values()
            .any(|of| paths_equal_ci(&of.path, target) || path_is_inside(&of.path, target))
    }
}
