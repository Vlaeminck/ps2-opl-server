use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::fs::{FileExt, OpenOptionsExt};

#[cfg(unix)]
use std::os::unix::fs::FileExt;

use crossbeam_channel::Sender;
use ps2opl_smb::server::ServerMetrics;
use ps2opl_smb::{ConnectedClient, EventLevel, MetricsSnapshot, Share, SmbEvent};

use crate::protocol::*;
use crate::udprdma::*;

#[cfg(windows)]
const WIN_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
#[cfg(windows)]
const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct UdpfsServerConfig {
    pub bind_ip: IpAddr,
    pub port: u16,
    pub share_root: PathBuf,
    pub allow_write: Arc<AtomicBool>,
    pub restrict_to_lan: bool,
    pub lan_subnet: Option<(Ipv4Addr, Ipv4Addr)>,
    pub allowed_client_ip: Option<Ipv4Addr>,
}

enum HandleKind {
    File {
        file: File,
        path: PathBuf,
        display_path: String,
        cursor: u64,
        writable: bool,
        read_logged: bool,
    },
    Dir {
        entries: Vec<(String, PathBuf)>,
        index: usize,
    },
}

struct WriteState {
    handle: i32,
    is_block: bool,
    sector_nr: u64,
    sector_count: u16,
    buf: Vec<u8>,
    received_chunks: u16,
    active: bool,
}

impl Default for WriteState {
    fn default() -> Self {
        Self {
            handle: -1,
            is_block: false,
            sector_nr: 0,
            sector_count: 0,
            buf: Vec::new(),
            received_chunks: 0,
            active: false,
        }
    }
}

struct UdpfsEngine {
    sock: UdpSocket,
    share: Share,
    allow_write_flag: Arc<AtomicBool>,
    restrict_to_lan: bool,
    lan_subnet: Option<(Ipv4Addr, Ipv4Addr)>,
    allowed_client_ip: Option<Ipv4Addr>,
    stop_flag: Arc<AtomicBool>,
    metrics: Arc<ServerMetrics>,
    event_tx: Option<Sender<SmbEvent>>,

    // UDPRDMA transport state
    tx_seq_nr: u16,
    tx_seq_nr_acked: u16,
    rx_seq_nr_expected: u16,
    tx_buffer: Vec<(u16, Vec<u8>)>,

    // Open handles preserved across IOP-reset discovery handoff (udpfs_ioman -> udpfs_fhi)
    handles: HashMap<i32, HandleKind>,
    next_handle: i32,
    write_state: WriteState,
    io_buf: Vec<u8>,
}

impl UdpfsEngine {
    fn allow_write(&self) -> bool {
        self.allow_write_flag.load(Ordering::Relaxed)
    }

    fn emit(&self, ev: SmbEvent) {
        if let Some(ref tx) = self.event_tx {
            let _ = tx.try_send(ev);
        }
    }

    fn is_peer_allowed(&self, ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => {
                if v4.is_loopback() {
                    return true;
                }
                if let Some(allowed) = self.allowed_client_ip {
                    return v4 == allowed;
                }
                if !self.restrict_to_lan {
                    return true;
                }
                if let Some((net_ip, mask)) = self.lan_subnet {
                    return (u32::from(net_ip) & u32::from(mask))
                        == (u32::from(v4) & u32::from(mask));
                }
                v4.is_private() || v4.is_link_local()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback() || (!self.restrict_to_lan && self.allowed_client_ip.is_none())
            }
        }
    }

    fn touch_client(&self, addr: SocketAddr, file: Option<String>) {
        if let Ok(mut map) = self.metrics.clients.lock() {
            let now = Instant::now();
            // Prune stale UDP peers idle for > 45 seconds
            map.retain(|k, v| *k == addr || v.last_activity.elapsed() < Duration::from_secs(45));
            let entry = map.entry(addr).or_insert_with(|| ConnectedClient {
                addr,
                connected_at: now,
                last_activity: now,
                last_file: None,
            });
            entry.last_activity = now;
            if let Some(f) = file {
                entry.last_file = Some(f);
            }
            self.metrics
                .active_connections
                .store(map.len() as u64, Ordering::Relaxed);
        }
    }

    fn run(mut self) {
        let mut rx_buf = [0u8; 2048];
        let _ = self.sock.set_read_timeout(Some(Duration::from_millis(200)));

        while !self.stop_flag.load(Ordering::Relaxed) {
            // Expire idle UDP clients periodically so UI reflects true active state
            if let Ok(mut map) = self.metrics.clients.lock() {
                let before = map.len();
                map.retain(|_, v| v.last_activity.elapsed() < Duration::from_secs(45));
                if map.len() != before {
                    self.metrics
                        .active_connections
                        .store(map.len() as u64, Ordering::Relaxed);
                }
            }

            let (n, peer) = match self.sock.recv_from(&mut rx_buf) {
                Ok(v) => v,
                Err(ref e)
                    if e.kind() == io::ErrorKind::TimedOut
                        || e.kind() == io::ErrorKind::WouldBlock =>
                {
                    continue;
                }
                Err(_) => continue,
            };

            if n < 6 {
                continue;
            }
            if !self.is_peer_allowed(peer.ip()) {
                self.emit(SmbEvent::smb(
                    EventLevel::Warn,
                    Some(peer.ip()),
                    Some("UDPFS"),
                    None,
                    format!("Paquete UDPFS bloqueado por filtro LAN desde {}.", peer.ip()),
                    Some("BLOCKED"),
                ));
                continue;
            }

            let Some(hdr) = BaseHeader::unpack(&rx_buf[..n]) else {
                continue;
            };
            match hdr.packet_type {
                PT_DISCOVERY => self.handle_discovery(&rx_buf[..n], peer),
                PT_DATA => self.handle_data(&rx_buf[..n], peer),
                _ => {}
            }
        }

        self.emit(SmbEvent::smb(
            EventLevel::Info,
            None,
            Some("UDPFS"),
            None,
            "Servidor UDPFS detenido.",
            Some("STOPPED"),
        ));
    }

    fn handle_discovery(&mut self, pkt: &[u8], peer: SocketAddr) {
        let Some(disc) = DiscHeader::unpack(&pkt[2..]) else {
            return;
        };
        if disc.service_id != UDPRDMA_SVC_UDPFS {
            return;
        }
        self.touch_client(peer, None);
        self.metrics.requests_processed.fetch_add(1, Ordering::Relaxed);

        // Reset UDPRDMA sequence state on (re-)discovery while preserving open
        // file handles so udpfs_fhi can continue reading the ISO/VMC handles
        // opened by udpfs_ioman prior to IOP reset.
        self.tx_seq_nr = 0;
        self.tx_seq_nr_acked = 0x0FFF;
        self.rx_seq_nr_expected = 0;
        self.tx_buffer.clear();
        self.write_state.active = false;

        let local_port = self.sock.local_addr().map(|a| a.port()).unwrap_or(UDPFS_PORT);
        let mut reply = [0u8; 6];
        reply[0..2].copy_from_slice(
            &BaseHeader {
                packet_type: PT_INFORM,
                seq_nr: 1,
            }
            .pack(),
        );
        reply[2..6].copy_from_slice(
            &DiscHeader {
                service_id: UDPRDMA_SVC_UDPFS,
                port: 0, // Reserved field (must be 0 per udprdma_packet.h)
            }
            .pack(),
        );
        let _ = self.sock.send_to(&reply, peer);

        self.emit(SmbEvent::smb(
            EventLevel::Success,
            Some(peer.ip()),
            Some("UDPFS_DISCOVERY"),
            None,
            format!(
                "PS2 descubierta por UDPFS ({}) -> INFORM puerto UDP {}.",
                peer.ip(),
                local_port
            ),
            Some("OK"),
        ));
    }

    fn handle_data(&mut self, pkt: &[u8], peer: SocketAddr) {
        let Some(hdr) = BaseHeader::unpack(pkt) else {
            return;
        };
        let Some(dh) = DataHeader::unpack(&pkt[2..]) else {
            return;
        };

        let payload_len = dh.payload_bytes();
        let raw_payload = &pkt[6..];
        let payload = &raw_payload[..payload_len.min(raw_payload.len())];

        // Process piggybacked ACK
        if (dh.flags & DF_ACK) != 0 {
            self.tx_seq_nr_acked = dh.seq_nr_ack;
            self.tx_buffer
                .retain(|(seq, _)| seq_is_unacked(*seq, dh.seq_nr_ack));
        }

        // Pure ACK
        if payload_len == 0 && (dh.flags & DF_ACK) != 0 {
            return;
        }

        // Pure NACK -> Go-Back-N retransmit
        if payload_len == 0 && (dh.flags & DF_ACK) == 0 {
            self.tx_seq_nr_acked = seq_prev(dh.seq_nr_ack);
            self.retransmit_from(peer, dh.seq_nr_ack);
            return;
        }

        // Sequence number validation
        if hdr.seq_nr != self.rx_seq_nr_expected {
            if hdr.seq_nr == seq_prev(self.rx_seq_nr_expected) {
                // Duplicate last packet -> re-ACK and retransmit last reply
                self.send_ack(peer, true);
                if let Some((first_seq, _)) = self.tx_buffer.first() {
                    let s = *first_seq;
                    self.retransmit_from(peer, s);
                }
                return;
            } else if hdr.seq_nr == 0 {
                // Client rebooted / re-established session (e.g. IOP reset handoff)
                // Preserve open handles so udpfs_fhi can read pre-opened ISO handle!
                self.tx_seq_nr = 0;
                self.tx_seq_nr_acked = 0x0FFF;
                self.rx_seq_nr_expected = 0;
                self.tx_buffer.clear();
                self.write_state.active = false;
            } else {
                self.send_ack(peer, false);
                return;
            }
        }

        self.rx_seq_nr_expected = seq_next(self.rx_seq_nr_expected);

        // Immediate UDPRDMA ACK so PS2 enters udprdma_recv() cleanly while we serve disk I/O
        self.send_ack(peer, true);

        if payload.is_empty() {
            return;
        }

        self.touch_client(peer, None);
        self.metrics.requests_processed.fetch_add(1, Ordering::Relaxed);

        match payload[0] {
            MSG_OPEN_REQ => self.handle_open(peer, payload),
            MSG_CLOSE_REQ => self.handle_close(peer, payload),
            MSG_READ_REQ => self.handle_read(peer, payload),
            MSG_WRITE_REQ => self.handle_write_req(peer, payload),
            MSG_WRITE_DATA => self.handle_write_data(peer, payload),
            MSG_LSEEK_REQ => self.handle_lseek(peer, payload),
            MSG_DREAD_REQ => self.handle_dread(peer, payload),
            MSG_GETSTAT_REQ => self.handle_getstat(peer, payload),
            MSG_MKDIR_REQ => self.handle_mkdir(peer, payload),
            MSG_REMOVE_REQ => self.handle_remove(peer, payload),
            MSG_RMDIR_REQ => self.handle_rmdir(peer, payload),
            MSG_BREAD_REQ => self.handle_bread(peer, payload),
            MSG_BWRITE_REQ => self.handle_bwrite_req(peer, payload),
            other => {
                self.emit(SmbEvent::smb(
                    EventLevel::Debug,
                    Some(peer.ip()),
                    Some("UDPFS"),
                    None,
                    format!("Mensaje UDPFS desconocido: 0x{:02X}", other),
                    None,
                ));
            }
        }
    }

    // -----------------------------------------------------------------------
    // UDPRDMA reliable send primitives (Immediate ACK + Go-Back-N window=8)
    // -----------------------------------------------------------------------
    fn send_ack(&self, peer: SocketAddr, is_ack: bool) {
        let mut pkt = [0u8; 6];
        pkt[0..2].copy_from_slice(
            &BaseHeader {
                packet_type: PT_DATA,
                seq_nr: self.tx_seq_nr,
            }
            .pack(),
        );
        let ack_nr = if is_ack {
            seq_prev(self.rx_seq_nr_expected)
        } else {
            self.rx_seq_nr_expected
        };
        pkt[2..6].copy_from_slice(
            &DataHeader {
                seq_nr_ack: ack_nr,
                flags: if is_ack { DF_ACK } else { 0 },
                hdr_word_count: 0,
                data_byte_count: 0,
            }
            .pack(),
        );
        let _ = self.sock.send_to(&pkt, peer);
    }

    fn send_data_packet(&mut self, peer: SocketAddr, header: &[u8], data: &[u8], fin: bool) {
        debug_assert_eq!(header.len() % 4, 0);
        let padded_data = (data.len() + 3) & !3;
        let mut pkt = Vec::with_capacity(6 + header.len() + padded_data);
        pkt.extend_from_slice(
            &BaseHeader {
                packet_type: PT_DATA,
                seq_nr: self.tx_seq_nr,
            }
            .pack(),
        );
        pkt.extend_from_slice(
            &DataHeader {
                seq_nr_ack: seq_prev(self.rx_seq_nr_expected),
                flags: DF_ACK | if fin { DF_FIN } else { 0 },
                hdr_word_count: (header.len() / 4) as u8,
                data_byte_count: padded_data as u16,
            }
            .pack(),
        );
        pkt.extend_from_slice(header);
        pkt.extend_from_slice(data);
        pkt.resize(6 + header.len() + padded_data, 0);

        let _ = self.sock.send_to(&pkt, peer);
        self.tx_buffer.push((self.tx_seq_nr, pkt));
        self.tx_seq_nr = seq_next(self.tx_seq_nr);
    }

    fn retransmit_from(&self, peer: SocketAddr, from_seq: u16) {
        for (seq, pkt) in &self.tx_buffer {
            let diff = seq.wrapping_sub(from_seq) & 0x0FFF;
            if diff < 2048 {
                let _ = self.sock.send_to(pkt, peer);
            }
        }
    }

    fn send_single_reply(&mut self, peer: SocketAddr, payload: &[u8]) {
        self.tx_buffer.clear();
        self.send_data_packet(peer, &[], payload, true);
        self.wait_for_final_ack(peer);
    }

    fn send_read_result(&mut self, peer: SocketAddr, result: i32, data_len: usize) {
        let hdr_bytes = pack_result_reply(result);
        self.tx_buffer.clear();

        if data_len == 0 {
            self.send_data_packet(peer, &hdr_bytes, &[], true);
            self.wait_for_final_ack(peer);
            return;
        }

        let max_chunk = optimal_chunk_size(data_len);
        let first_max = max_chunk.min(MAX_DATA_PAYLOAD - hdr_bytes.len());
        let first_len = first_max.min(data_len);
        let first_is_last = first_len >= data_len;

        // Borrow io_buf slice cleanly by copying only the single 1.4 KiB packet payload
        let first_slice = self.io_buf[..first_len].to_vec();
        self.send_data_packet(peer, &hdr_bytes, &first_slice, first_is_last);

        let mut offset = first_len;
        let mut window_retries = 0usize;

        while offset < data_len {
            if seq_in_flight(self.tx_seq_nr, self.tx_seq_nr_acked) >= SEND_WINDOW {
                let old_acked = self.tx_seq_nr_acked;
                self.wait_for_window_ack(peer);
                if self.tx_seq_nr_acked == old_acked {
                    window_retries += 1;
                    if window_retries >= MAX_WINDOW_RETRIES {
                        self.metrics.errors.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                } else {
                    window_retries = 0;
                }
                continue;
            }
            window_retries = 0;
            let chunk_len = max_chunk.min(data_len - offset);
            let is_last = offset + chunk_len >= data_len;
            let chunk = self.io_buf[offset..offset + chunk_len].to_vec();
            self.send_data_packet(peer, &[], &chunk, is_last);
            offset += chunk_len;
        }

        self.wait_for_final_ack(peer);
    }

    fn wait_for_window_ack(&mut self, peer: SocketAddr) {
        let mut buf = [0u8; 2048];
        let _ = self
            .sock
            .set_read_timeout(Some(Duration::from_millis(WINDOW_ACK_TIMEOUT_MS)));
        loop {
            match self.sock.recv_from(&mut buf) {
                Ok((n, _)) if n >= 6 => {
                    let Some(hdr) = BaseHeader::unpack(&buf[..n]) else {
                        continue;
                    };
                    if hdr.packet_type != PT_DATA {
                        continue;
                    }
                    let Some(dh) = DataHeader::unpack(&buf[2..n]) else {
                        continue;
                    };
                    if dh.data_byte_count > 0 || dh.hdr_word_count > 0 {
                        continue;
                    }
                    if (dh.flags & DF_ACK) != 0 {
                        self.tx_seq_nr_acked = dh.seq_nr_ack;
                        self.tx_buffer
                            .retain(|(seq, _)| seq_is_unacked(*seq, dh.seq_nr_ack));
                        break;
                    } else {
                        self.tx_seq_nr_acked = seq_prev(dh.seq_nr_ack);
                        self.retransmit_from(peer, dh.seq_nr_ack);
                    }
                }
                Ok(_) => continue,
                Err(_) => {
                    if let Some((first_seq, _)) = self.tx_buffer.first() {
                        let s = *first_seq;
                        self.retransmit_from(peer, s);
                    }
                    break;
                }
            }
        }
        let _ = self.sock.set_read_timeout(Some(Duration::from_millis(200)));
    }

    fn wait_for_final_ack(&mut self, peer: SocketAddr) {
        let fin_seq = seq_prev(self.tx_seq_nr);
        let mut buf = [0u8; 2048];

        for _ in 0..=MAX_WINDOW_RETRIES {
            let _ = self
                .sock
                .set_read_timeout(Some(Duration::from_millis(WINDOW_ACK_TIMEOUT_MS)));
            let mut confirmed = false;
            loop {
                match self.sock.recv_from(&mut buf) {
                    Ok((n, _)) if n >= 6 => {
                        let Some(hdr) = BaseHeader::unpack(&buf[..n]) else {
                            continue;
                        };
                        if hdr.packet_type != PT_DATA {
                            continue;
                        }
                        let Some(dh) = DataHeader::unpack(&buf[2..n]) else {
                            continue;
                        };
                        if dh.data_byte_count == 0 && dh.hdr_word_count == 0 {
                            if (dh.flags & DF_ACK) != 0 {
                                self.tx_seq_nr_acked = dh.seq_nr_ack;
                                self.tx_buffer
                                    .retain(|(seq, _)| seq_is_unacked(*seq, dh.seq_nr_ack));
                                if dh.seq_nr_ack == fin_seq {
                                    self.tx_buffer.clear();
                                    confirmed = true;
                                    break;
                                }
                            } else {
                                self.retransmit_from(peer, dh.seq_nr_ack);
                            }
                        }
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            if confirmed || self.tx_buffer.is_empty() {
                break;
            }
            if let Some((first_seq, _)) = self.tx_buffer.first() {
                let s = *first_seq;
                self.retransmit_from(peer, s);
            }
        }
        let _ = self.sock.set_read_timeout(Some(Duration::from_millis(200)));
    }

    // -----------------------------------------------------------------------
    // UDPFS Operation Handlers
    // -----------------------------------------------------------------------
    fn alloc_handle(&mut self, kind: HandleKind) -> Result<i32, i32> {
        if self.handles.len() >= MAX_HANDLES {
            return Err(ERR_EMFILE);
        }
        let h = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        self.handles.insert(h, kind);
        Ok(h)
    }

    fn handle_open(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 8 {
            self.send_single_reply(peer, &pack_open_reply(ERR_EINVAL, Ps2Stat::default()));
            return;
        }
        let is_dir = payload[1] != 0;
        let flags = u16::from_le_bytes([payload[2], payload[3]]);
        let path = decode_cstr(&payload[8..]);

        let Some(local) = self.share.resolve(&path) else {
            self.emit(SmbEvent::files(
                EventLevel::Warn,
                Some(peer.ip()),
                Some("UDPFS_OPEN"),
                Some(path),
                "Ruta rechazada por seguridad (fuera de la carpeta compartida).",
                Some("EACCES"),
            ));
            self.send_single_reply(peer, &pack_open_reply(ERR_EACCES, Ps2Stat::default()));
            return;
        };

        let rel = self.share.display_relative(&local);

        if is_dir {
            match fs::read_dir(&local) {
                Ok(rd) => {
                    let mut entries: Vec<(String, PathBuf)> = rd
                        .flatten()
                        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                        .collect();
                    entries.sort_by(|a, b| a.0.cmp(&b.0));
                    let count = entries.len();
                    let stat = fs::metadata(&local)
                        .map(|m| Ps2Stat::from_metadata(&m))
                        .unwrap_or_default();
                    match self.alloc_handle(HandleKind::Dir { entries, index: 0 }) {
                        Ok(h) => {
                            self.emit(SmbEvent::files(
                                EventLevel::Info,
                                Some(peer.ip()),
                                Some("UDPFS_DOPEN"),
                                Some(rel.clone()),
                                format!("Listado UDPFS '{}' ({} elementos, handle {}).", rel, count, h),
                                Some("OK"),
                            ));
                            self.send_single_reply(peer, &pack_open_reply(h, stat));
                        }
                        Err(e) => {
                            self.send_single_reply(peer, &pack_open_reply(e, Ps2Stat::default()))
                        }
                    }
                }
                Err(e) => {
                    self.send_single_reply(
                        peer,
                        &pack_open_reply(io_err_to_errno(&e), Ps2Stat::default()),
                    );
                }
            }
            return;
        }

        // File open
        let access = flags & 0x03;
        let wants_write = access == PS2_O_WRONLY
            || access == PS2_O_RDWR
            || (flags & (PS2_O_CREAT | PS2_O_TRUNC | PS2_O_APPEND)) != 0;

        if wants_write && !self.allow_write() {
            self.emit(SmbEvent::files(
                EventLevel::Warn,
                Some(peer.ip()),
                Some("UDPFS_OPEN"),
                Some(rel),
                "Apertura de escritura denegada (modo solo lectura activo).",
                Some("EACCES"),
            ));
            self.send_single_reply(peer, &pack_open_reply(ERR_EACCES, Ps2Stat::default()));
            return;
        }

        if !local.exists() && (flags & PS2_O_CREAT) == 0 {
            self.send_single_reply(peer, &pack_open_reply(ERR_ENOENT, Ps2Stat::default()));
            return;
        }

        if (flags & PS2_O_CREAT) != 0 {
            if let Some(parent) = local.parent() {
                let _ = fs::create_dir_all(parent);
            }
        }

        let mut opts = OpenOptions::new();
        opts.read(true);
        if wants_write {
            opts.write(true);
            if (flags & PS2_O_CREAT) != 0 {
                opts.create(true);
            }
            if (flags & PS2_O_TRUNC) != 0 {
                opts.truncate(true);
            }
        }
        #[cfg(windows)]
        {
            opts.share_mode(WIN_SHARE_ALL);
            if !wants_write {
                opts.custom_flags(FILE_FLAG_SEQUENTIAL_SCAN);
            }
        }

        match opts.open(&local) {
            Ok(mut f) => {
                let cursor = if (flags & PS2_O_APPEND) != 0 {
                    f.seek(SeekFrom::End(0)).unwrap_or(0)
                } else {
                    0
                };
                let stat = f
                    .metadata()
                    .map(|m| Ps2Stat::from_metadata(&m))
                    .unwrap_or_default();
                let total_mb = (((stat.hisize as u64) << 32) | (stat.size as u64)) as f64 / 1_048_576.0;
                match self.alloc_handle(HandleKind::File {
                    file: f,
                    path: local,
                    display_path: rel.clone(),
                    cursor,
                    writable: wants_write,
                    read_logged: false,
                }) {
                    Ok(h) => {
                        self.touch_client(peer, Some(rel.clone()));
                        self.emit(SmbEvent::files(
                            EventLevel::Info,
                            Some(peer.ip()),
                            Some("UDPFS_OPEN"),
                            Some(rel.clone()),
                            format!("UDPFS abrió {} ({:.2} MB, handle {}).", rel, total_mb, h),
                            Some("OK"),
                        ));
                        self.send_single_reply(peer, &pack_open_reply(h, stat));
                    }
                    Err(e) => self.send_single_reply(peer, &pack_open_reply(e, Ps2Stat::default())),
                }
            }
            Err(e) => {
                self.send_single_reply(
                    peer,
                    &pack_open_reply(io_err_to_errno(&e), Ps2Stat::default()),
                );
            }
        }
    }

    fn handle_close(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 8 {
            self.send_single_reply(peer, &pack_close_reply(ERR_EINVAL));
            return;
        }
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        if handle == 0 {
            self.send_single_reply(peer, &pack_close_reply(0));
            return;
        }
        if self.handles.remove(&handle).is_some() {
            self.send_single_reply(peer, &pack_close_reply(0));
        } else {
            self.send_single_reply(peer, &pack_close_reply(ERR_EBADF));
        }
    }

    fn handle_read(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 12 {
            self.send_read_result(peer, ERR_EINVAL, 0);
            return;
        }
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let req_size = (u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize)
            .min(UDPFS_MAX_READ);

        let read_res = match self.handles.get_mut(&handle) {
            Some(HandleKind::File {
                file,
                display_path,
                cursor,
                read_logged,
                ..
            }) => {
                let buf = &mut self.io_buf[..req_size];
                match read_at_exact(file, *cursor, buf) {
                    Ok(n) => {
                        let start_off = *cursor;
                        *cursor = cursor.saturating_add(n as u64);
                        let first_log = if !*read_logged {
                            *read_logged = true;
                            Some((display_path.clone(), start_off))
                        } else {
                            None
                        };
                        Ok((n, first_log))
                    }
                    Err(e) => Err(io_err_to_errno(&e)),
                }
            }
            _ => Err(ERR_EBADF),
        };

        match read_res {
            Ok((n, first_log)) => {
                self.metrics
                    .bytes_read
                    .fetch_add(n as u64, Ordering::Relaxed);
                if let Some((p, off)) = first_log {
                    self.emit(SmbEvent::files(
                        EventLevel::Info,
                        Some(peer.ip()),
                        Some("UDPFS_READ"),
                        Some(p.clone()),
                        format!("Leyendo por UDPFS {} (offset {}).", p, off),
                        Some("OK"),
                    ));
                }
                self.send_read_result(peer, n as i32, n);
            }
            Err(code) => self.send_read_result(peer, code, 0),
        }
    }

    fn handle_bread(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 16 {
            self.send_read_result(peer, ERR_EINVAL, 0);
            return;
        }
        let sector_count = u16::from_le_bytes([payload[2], payload[3]]) as usize;
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let sec_lo = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as u64;
        let sec_hi = u32::from_le_bytes(payload[12..16].try_into().unwrap()) as u64;
        let sector_nr = sec_lo | (sec_hi << 32);
        let total_size = (sector_count * (SECTOR_SIZE as usize)).min(UDPFS_MAX_READ);
        let offset = sector_nr.saturating_mul(SECTOR_SIZE);

        let read_res = match self.handles.get_mut(&handle) {
            Some(HandleKind::File {
                file,
                display_path,
                read_logged,
                ..
            }) => {
                let buf = &mut self.io_buf[..total_size];
                match read_at_exact(file, offset, buf) {
                    Ok(n) => {
                        let first_log = if !*read_logged {
                            *read_logged = true;
                            Some((display_path.clone(), offset))
                        } else {
                            None
                        };
                        Ok((n, first_log))
                    }
                    Err(e) => Err(io_err_to_errno(&e)),
                }
            }
            _ => Err(ERR_EBADF),
        };

        match read_res {
            Ok((n, first_log)) => {
                self.metrics
                    .bytes_read
                    .fetch_add(n as u64, Ordering::Relaxed);
                if let Some((p, off)) = first_log {
                    self.emit(SmbEvent::files(
                        EventLevel::Info,
                        Some(peer.ip()),
                        Some("UDPFS_BREAD"),
                        Some(p.clone()),
                        format!("Streaming UDPFS en juego: {} (offset {}).", p, off),
                        Some("OK"),
                    ));
                }
                self.send_read_result(peer, n as i32, n);
            }
            Err(code) => self.send_read_result(peer, code, 0),
        }
    }

    fn handle_write_req(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 12 {
            return;
        }
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let size = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;

        if !self.allow_write() {
            self.send_single_reply(peer, &pack_write_done(ERR_EACCES));
            return;
        }
        if !matches!(self.handles.get(&handle), Some(HandleKind::File { .. })) {
            self.send_single_reply(peer, &pack_write_done(ERR_EBADF));
            return;
        }

        self.write_state = WriteState {
            handle,
            is_block: false,
            sector_nr: 0,
            sector_count: 0,
            buf: Vec::with_capacity(size.min(UDPFS_MAX_READ)),
            received_chunks: 0,
            active: true,
        };

        if payload.len() > 12 {
            self.handle_write_data(peer, &payload[12..]);
        }
    }

    fn handle_bwrite_req(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 16 {
            return;
        }
        let sector_count = u16::from_le_bytes([payload[2], payload[3]]);
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let sec_lo = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as u64;
        let sec_hi = u32::from_le_bytes(payload[12..16].try_into().unwrap()) as u64;
        let sector_nr = sec_lo | (sec_hi << 32);

        if !self.allow_write() {
            self.send_single_reply(peer, &pack_write_done(ERR_EACCES));
            return;
        }
        if !matches!(self.handles.get(&handle), Some(HandleKind::File { .. })) {
            self.send_single_reply(peer, &pack_write_done(ERR_EBADF));
            return;
        }

        self.write_state = WriteState {
            handle,
            is_block: true,
            sector_nr,
            sector_count,
            buf: Vec::with_capacity((sector_count as usize) * (SECTOR_SIZE as usize)),
            received_chunks: 0,
            active: true,
        };

        if payload.len() > 16 {
            self.handle_write_data(peer, &payload[16..]);
        }
    }

    fn handle_write_data(&mut self, peer: SocketAddr, payload: &[u8]) {
        if !self.write_state.active || payload.len() < 8 {
            return;
        }
        let chunk_nr = u16::from_le_bytes([payload[2], payload[3]]);
        let chunk_size = u16::from_le_bytes([payload[4], payload[5]]) as usize;
        let total_chunks = u16::from_le_bytes([payload[6], payload[7]]);

        if chunk_nr != self.write_state.received_chunks {
            return;
        }
        let end = (8 + chunk_size).min(payload.len());
        self.write_state.buf.extend_from_slice(&payload[8..end]);
        self.write_state.received_chunks += 1;

        if self.write_state.received_chunks >= total_chunks {
            let st = std::mem::take(&mut self.write_state);
            let res = self.commit_write(&st);
            if res >= 0 {
                self.metrics
                    .bytes_written
                    .fetch_add(st.buf.len() as u64, Ordering::Relaxed);
            }
            self.send_single_reply(peer, &pack_write_done(res));
        }
    }

    fn commit_write(&mut self, st: &WriteState) -> i32 {
        let Some(HandleKind::File {
            file,
            path,
            cursor,
            writable,
            ..
        }) = self.handles.get_mut(&st.handle)
        else {
            return ERR_EBADF;
        };

        // Ensure writable handle if opened read-only earlier and upgraded for VMC bwrite
        if !*writable {
            let mut opts = OpenOptions::new();
            opts.read(true).write(true);
            #[cfg(windows)]
            opts.share_mode(WIN_SHARE_ALL);
            match opts.open(&*path) {
                Ok(new_f) => {
                    *file = new_f;
                    *writable = true;
                }
                Err(e) => return io_err_to_errno(&e),
            }
        }

        if st.is_block {
            let expected = (st.sector_count as usize) * (SECTOR_SIZE as usize);
            let data = &st.buf[..expected.min(st.buf.len())];
            let off = st.sector_nr.saturating_mul(SECTOR_SIZE);
            match write_at_exact(file, off, data).and_then(|_| file.sync_data()) {
                Ok(()) => 0,
                Err(e) => io_err_to_errno(&e),
            }
        } else {
            let off = *cursor;
            match write_at_exact(file, off, &st.buf).and_then(|_| file.sync_data()) {
                Ok(()) => {
                    *cursor = cursor.saturating_add(st.buf.len() as u64);
                    st.buf.len() as i32
                }
                Err(e) => io_err_to_errno(&e),
            }
        }
    }

    fn handle_lseek(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 16 {
            self.send_single_reply(peer, &pack_lseek_reply(ERR_EINVAL as i64));
            return;
        }
        let whence = payload[1];
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let off_lo = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as u64;
        let off_hi = i32::from_le_bytes(payload[12..16].try_into().unwrap()) as i64;
        let offset = (off_hi << 32) | (off_lo as i64);

        let res: i64 = match self.handles.get_mut(&handle) {
            Some(HandleKind::File { file, cursor, .. }) => {
                let file_len = file.metadata().map(|m| m.len()).unwrap_or(0) as i64;
                let base: i64 = match whence {
                    0 => 0,               // SEEK_SET
                    1 => *cursor as i64,  // SEEK_CUR
                    2 => file_len,        // SEEK_END
                    _ => -1,
                };
                if base < 0 {
                    ERR_EINVAL as i64
                } else {
                    let next = base.saturating_add(offset);
                    if next < 0 {
                        ERR_EINVAL as i64
                    } else {
                        *cursor = next as u64;
                        next
                    }
                }
            }
            _ => ERR_EBADF as i64,
        };

        self.send_single_reply(peer, &pack_lseek_reply(res));
    }

    fn handle_dread(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 8 {
            self.send_single_reply(peer, &pack_dread_reply(ERR_EINVAL, None, Ps2Stat::default()));
            return;
        }
        let handle = i32::from_le_bytes(payload[4..8].try_into().unwrap());

        let next_entry = match self.handles.get_mut(&handle) {
            Some(HandleKind::Dir { entries, index }) => {
                if *index >= entries.len() {
                    Ok(None)
                } else {
                    let item = entries[*index].clone();
                    *index += 1;
                    Ok(Some(item))
                }
            }
            _ => Err(ERR_EBADF),
        };

        match next_entry {
            Ok(Some((name, path))) => {
                let stat = fs::metadata(&path)
                    .map(|m| Ps2Stat::from_metadata(&m))
                    .unwrap_or_default();
                self.send_single_reply(peer, &pack_dread_reply(1, Some(&name), stat));
            }
            Ok(None) => {
                self.send_single_reply(peer, &pack_dread_reply(0, None, Ps2Stat::default()));
            }
            Err(code) => {
                self.send_single_reply(peer, &pack_dread_reply(code, None, Ps2Stat::default()));
            }
        }
    }

    fn handle_getstat(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 4 {
            self.send_single_reply(peer, &pack_getstat_reply(ERR_EINVAL, Ps2Stat::default()));
            return;
        }
        let path = decode_cstr(&payload[4..]);
        let Some(local) = self.share.resolve(&path) else {
            self.send_single_reply(peer, &pack_getstat_reply(ERR_EACCES, Ps2Stat::default()));
            return;
        };
        match fs::metadata(&local) {
            Ok(meta) => {
                self.send_single_reply(
                    peer,
                    &pack_getstat_reply(0, Ps2Stat::from_metadata(&meta)),
                );
            }
            Err(e) => {
                self.send_single_reply(
                    peer,
                    &pack_getstat_reply(io_err_to_errno(&e), Ps2Stat::default()),
                );
            }
        }
    }

    fn handle_mkdir(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 4 {
            self.send_single_reply(peer, &pack_result_reply(ERR_EINVAL));
            return;
        }
        if !self.allow_write() {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        }
        let path = decode_cstr(&payload[4..]);
        let Some(local) = self.share.resolve(&path) else {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        };
        let res = match fs::create_dir(&local) {
            Ok(()) => 0,
            Err(e) => io_err_to_errno(&e),
        };
        self.send_single_reply(peer, &pack_result_reply(res));
    }

    fn handle_remove(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 4 {
            self.send_single_reply(peer, &pack_result_reply(ERR_EINVAL));
            return;
        }
        if !self.allow_write() {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        }
        let path = decode_cstr(&payload[4..]);
        let Some(local) = self.share.resolve(&path) else {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        };
        if self.share.is_root(&local) {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        }
        let res = match fs::remove_file(&local) {
            Ok(()) => 0,
            Err(e) => io_err_to_errno(&e),
        };
        self.send_single_reply(peer, &pack_result_reply(res));
    }

    fn handle_rmdir(&mut self, peer: SocketAddr, payload: &[u8]) {
        if payload.len() < 4 {
            self.send_single_reply(peer, &pack_result_reply(ERR_EINVAL));
            return;
        }
        if !self.allow_write() {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        }
        let path = decode_cstr(&payload[4..]);
        let Some(local) = self.share.resolve(&path) else {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        };
        if self.share.is_root(&local) {
            self.send_single_reply(peer, &pack_result_reply(ERR_EACCES));
            return;
        }
        let res = match fs::remove_dir(&local) {
            Ok(()) => 0,
            Err(e) => io_err_to_errno(&e),
        };
        self.send_single_reply(peer, &pack_result_reply(res));
    }
}

fn read_at_exact(file: &File, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
    let mut total = 0usize;
    while total < dst.len() {
        let cur = offset.saturating_add(total as u64);
        #[cfg(windows)]
        let n = file.seek_read(&mut dst[total..], cur)?;
        #[cfg(unix)]
        let n = file.read_at(&mut dst[total..], cur)?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn write_at_exact(file: &File, offset: u64, src: &[u8]) -> io::Result<()> {
    let mut total = 0usize;
    while total < src.len() {
        let cur = offset.saturating_add(total as u64);
        #[cfg(windows)]
        let n = file.seek_write(&src[total..], cur)?;
        #[cfg(unix)]
        let n = file.write_at(&src[total..], cur)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "write zero"));
        }
        total += n;
    }
    Ok(())
}

// Keep unused Read/Write imports suppressed on platforms using FileExt directly
#[allow(dead_code)]
fn _use_traits<T: Read + Write>(_: &T) {}

pub struct UdpfsServerHandle {
    pub bound_addr: SocketAddr,
    stop_flag: Arc<AtomicBool>,
    metrics: Arc<ServerMetrics>,
    worker: Option<JoinHandle<()>>,
}

impl UdpfsServerHandle {
    pub fn start(
        config: UdpfsServerConfig,
        event_tx: Option<Sender<SmbEvent>>,
    ) -> io::Result<Self> {
        let share = Share::new("udpfs", &config.share_root)?;
        // Bind on 0.0.0.0:<port> (or bind_ip) so broadcast DISCOVERY packets reach the socket
        let bind_addr = SocketAddr::new(config.bind_ip, config.port);
        let sock = UdpSocket::bind(bind_addr)?;
        sock.set_broadcast(true)?;
        let bound_addr = sock.local_addr()?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let metrics = Arc::new(ServerMetrics::new());

        if let Some(ref tx) = event_tx {
            let _ = tx.try_send(SmbEvent::smb(
                EventLevel::Success,
                None,
                Some("UDPFS"),
                None,
                format!(
                    "Servidor UDPFS (Ultra-Rápido) escuchando en UDP {}:{} (auto-descubrimiento 0xF5F5, {}).",
                    bound_addr.ip(),
                    bound_addr.port(),
                    if config.allow_write.load(Ordering::Relaxed) {
                        "lectura/escritura"
                    } else {
                        "solo lectura"
                    }
                ),
                Some("LISTENING"),
            ));
        }

        let engine = UdpfsEngine {
            sock,
            share,
            allow_write_flag: config.allow_write,
            restrict_to_lan: config.restrict_to_lan,
            lan_subnet: config.lan_subnet,
            allowed_client_ip: config.allowed_client_ip,
            stop_flag: Arc::clone(&stop_flag),
            metrics: Arc::clone(&metrics),
            event_tx,
            tx_seq_nr: 0,
            tx_seq_nr_acked: 0x0FFF,
            rx_seq_nr_expected: 0,
            tx_buffer: Vec::new(),
            handles: HashMap::new(),
            next_handle: 1,
            write_state: WriteState::default(),
            io_buf: vec![0u8; UDPFS_MAX_READ],
        };

        let worker = thread::Builder::new()
            .name("ps2opl-udpfs-worker".to_string())
            .spawn(move || engine.run())?;

        Ok(Self {
            bound_addr,
            stop_flag,
            metrics,
            worker: Some(worker),
        })
    }

    pub fn metrics(&self) -> MetricsSnapshot {
        self.metrics.snapshot()
    }

    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for UdpfsServerHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}
