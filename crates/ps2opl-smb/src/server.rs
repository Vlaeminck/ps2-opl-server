use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;

use crate::handlers;
use crate::protocol::{
    cmd_name, pack_header, recv_frame, send_smb_reply, RecvFrame, SmbRequest, SMB2_MAGIC,
    STATUS_SUCCESS,
};
use crate::session::ConnState;
use crate::share::Share;
use crate::{ConnectedClient, EventLevel, MetricsSnapshot, SmbEvent};

#[derive(Debug, Clone)]
pub struct SmbServerConfig {
    pub bind_ip: IpAddr,
    pub port: u16,
    pub share_name: String,
    pub share_root: PathBuf,
    pub allow_write: Arc<AtomicBool>,
    pub restrict_to_lan: bool,
    pub lan_subnet: Option<(Ipv4Addr, Ipv4Addr)>,
    pub allowed_client_ip: Option<Ipv4Addr>,
    pub credentials: Option<(String, String)>,
}

pub struct ServerMetrics {
    pub bytes_read: AtomicU64,
    pub bytes_written: AtomicU64,
    pub requests_processed: AtomicU64,
    pub errors: AtomicU64,
    pub active_connections: AtomicU64,
    pub started_at: Instant,
    pub clients: Mutex<HashMap<SocketAddr, ConnectedClient>>,
}

impl Default for ServerMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerMetrics {
    pub fn new() -> Self {
        Self {
            bytes_read: AtomicU64::new(0),
            bytes_written: AtomicU64::new(0),
            requests_processed: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            active_connections: AtomicU64::new(0),
            started_at: Instant::now(),
            clients: Mutex::new(HashMap::new()),
        }
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let clients = self
            .clients
            .lock()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        MetricsSnapshot {
            bytes_read: self.bytes_read.load(Ordering::Relaxed),
            bytes_written: self.bytes_written.load(Ordering::Relaxed),
            requests_processed: self.requests_processed.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            active_connections: self.active_connections.load(Ordering::Relaxed),
            uptime: self.started_at.elapsed(),
            connected_clients: clients,
        }
    }
}

pub struct ServerContext {
    pub share: Share,
    pub allow_write_flag: Arc<AtomicBool>,
    pub restrict_to_lan: bool,
    pub lan_subnet: Option<(Ipv4Addr, Ipv4Addr)>,
    pub allowed_client_ip: Option<Ipv4Addr>,
    pub credentials: Option<(String, String)>,
    pub stop_flag: Arc<AtomicBool>,
    pub metrics: Arc<ServerMetrics>,
    pub event_tx: Option<Sender<SmbEvent>>,
    pub mutate_lock: Mutex<()>,
}

impl ServerContext {
    pub fn allow_write(&self) -> bool {
        self.allow_write_flag.load(Ordering::Relaxed)
    }

    pub fn emit(&self, ev: SmbEvent) {
        if let Some(ref tx) = self.event_tx {
            let _ = tx.try_send(ev);
        }
    }

    pub fn touch_client(&self, addr: SocketAddr, current_file: Option<String>) {
        if let Ok(mut map) = self.metrics.clients.lock() {
            if let Some(c) = map.get_mut(&addr) {
                c.last_activity = Instant::now();
                if let Some(f) = current_file {
                    c.last_file = Some(f);
                }
            }
        }
    }

    pub fn is_peer_allowed(&self, ip: IpAddr) -> bool {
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
                    let net_a = u32::from(net_ip) & u32::from(mask);
                    let net_b = u32::from(v4) & u32::from(mask);
                    return net_a == net_b;
                }
                v4.is_private() || v4.is_link_local()
            }
            IpAddr::V6(v6) => {
                if v6.is_loopback() {
                    return true;
                }
                !self.restrict_to_lan && self.allowed_client_ip.is_none()
            }
        }
    }
}

pub struct SmbServerHandle {
    pub bound_addr: SocketAddr,
    stop_flag: Arc<AtomicBool>,
    metrics: Arc<ServerMetrics>,
    listener_thread: Option<JoinHandle<()>>,
}

impl SmbServerHandle {
    pub fn start(config: SmbServerConfig, event_tx: Option<Sender<SmbEvent>>) -> io::Result<Self> {
        let share = Share::new(&config.share_name, &config.share_root)?;
        let bind_addr = SocketAddr::new(config.bind_ip, config.port);
        let listener = TcpListener::bind(bind_addr)?;
        listener.set_nonblocking(true)?;
        let bound_addr = listener.local_addr()?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let metrics = Arc::new(ServerMetrics::new());

        let ctx = Arc::new(ServerContext {
            share,
            allow_write_flag: config.allow_write,
            restrict_to_lan: config.restrict_to_lan,
            lan_subnet: config.lan_subnet,
            allowed_client_ip: config.allowed_client_ip,
            credentials: config.credentials,
            stop_flag: Arc::clone(&stop_flag),
            metrics: Arc::clone(&metrics),
            event_tx,
            mutate_lock: Mutex::new(()),
        });

        ctx.emit(SmbEvent::smb(
            EventLevel::Success,
            None,
            None,
            None,
            format!(
                "Servidor SMBv1 escuchando en {}:{} (recurso '{}', {}).",
                bound_addr.ip(),
                bound_addr.port(),
                ctx.share.name,
                if ctx.allow_write() {
                    "lectura/escritura"
                } else {
                    "solo lectura"
                }
            ),
            Some("LISTENING"),
        ));

        let ctx_thread = Arc::clone(&ctx);
        let listener_thread = thread::Builder::new()
            .name("ps2opl-smb-listener".to_string())
            .spawn(move || accept_loop(listener, ctx_thread))?;

        Ok(Self {
            bound_addr,
            stop_flag,
            metrics,
            listener_thread: Some(listener_thread),
        })
    }

    pub fn metrics(&self) -> MetricsSnapshot {
        self.metrics.snapshot()
    }

    pub fn is_running(&self) -> bool {
        !self.stop_flag.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SmbServerHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
    }
}

fn accept_loop(listener: TcpListener, ctx: Arc<ServerContext>) {
    while !ctx.stop_flag.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if !ctx.is_peer_allowed(peer.ip()) {
                    ctx.emit(SmbEvent::smb(
                        EventLevel::Warn,
                        Some(peer.ip()),
                        None,
                        None,
                        format!(
                            "Conexión bloqueada por restricción de red local desde {}.",
                            peer.ip()
                        ),
                        Some("BLOCKED"),
                    ));
                    drop(stream);
                    continue;
                }

                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

                let ctx_conn = Arc::clone(&ctx);
                let _ = thread::Builder::new()
                    .name(format!("ps2opl-smb-{}", peer))
                    .spawn(move || serve_connection(stream, peer, ctx_conn));
            }
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                if !ctx.stop_flag.load(Ordering::Relaxed) {
                    ctx.metrics.errors.fetch_add(1, Ordering::Relaxed);
                    ctx.emit(SmbEvent::smb(
                        EventLevel::Error,
                        None,
                        None,
                        None,
                        format!("Error aceptando conexión TCP: {}", e),
                        Some("ACCEPT_ERROR"),
                    ));
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    ctx.emit(SmbEvent::smb(
        EventLevel::Info,
        None,
        None,
        None,
        "Servidor SMBv1 detenido.",
        Some("STOPPED"),
    ));
}

fn serve_connection(mut stream: TcpStream, peer: SocketAddr, ctx: Arc<ServerContext>) {
    ctx.metrics
        .active_connections
        .fetch_add(1, Ordering::Relaxed);
    if let Ok(mut map) = ctx.metrics.clients.lock() {
        let now = Instant::now();
        map.insert(
            peer,
            ConnectedClient {
                addr: peer,
                connected_at: now,
                last_activity: now,
                last_file: None,
            },
        );
    }

    ctx.emit(SmbEvent::smb(
        EventLevel::Success,
        Some(peer.ip()),
        None,
        None,
        format!("Nueva conexión desde {}.", peer.ip()),
        Some("CONNECTED"),
    ));

    let mut conn = ConnState::new(peer);

    loop {
        if ctx.stop_flag.load(Ordering::Relaxed) {
            break;
        }

        match recv_frame(&mut stream, &mut conn.recv_buf) {
            Ok(RecvFrame::Eof) => break,
            Ok(RecvFrame::KeepAlive) => continue,
            Ok(RecvFrame::Message) => {}
            Err(ref e)
                if e.kind() == io::ErrorKind::TimedOut
                    || e.kind() == io::ErrorKind::WouldBlock =>
            {
                // Timeout allows periodic checking of stop_flag while keeping idle PS2 session alive
                continue;
            }
            Err(e) => {
                ctx.metrics.errors.fetch_add(1, Ordering::Relaxed);
                ctx.emit(SmbEvent::smb(
                    EventLevel::Warn,
                    Some(peer.ip()),
                    None,
                    None,
                    format!("Conexión interrumpida con {}: {}", peer.ip(), e),
                    Some("IO_ERROR"),
                ));
                break;
            }
        }

        if conn.recv_buf.len() >= 4 && conn.recv_buf[0..4] == SMB2_MAGIC {
            ctx.emit(SmbEvent::smb(
                EventLevel::Warn,
                Some(peer.ip()),
                None,
                None,
                "Cliente SMB2/3 detectado y rechazado (este servidor es exclusivo para SMBv1/OPL).",
                Some("SMB2_REJECTED"),
            ));
            break;
        }

        // Borrow recv_buf independently so handlers can mutate `conn` cleanly.
        let msg = std::mem::take(&mut conn.recv_buf);
        let reply_opt = SmbRequest::parse(&msg).map(|req| {
            let reply = handlers::dispatch(&ctx, &mut conn, &req);
            let uid = reply.uid_override.unwrap_or(req.uid);
            let tid = reply.tid_override.unwrap_or(req.tid);
            let hdr = pack_header(req.cmd, reply.status, tid, req.pid, uid, req.mid);
            (req.cmd, hdr, reply)
        });
        conn.recv_buf = msg;

        let Some((cmd, hdr, reply)) = reply_opt else {
            continue;
        };

        if reply.status != STATUS_SUCCESS {
            conn.errors += 1;
            // Probe misses on optional OPL files (CFG/ART/VMC) are normal, don't inflate error count
            let is_probe_miss = reply.status == crate::protocol::STATUS_OBJECT_NAME_NOT_FOUND
                && matches!(
                    cmd,
                    crate::protocol::SMB_COM_OPEN_ANDX
                        | crate::protocol::SMB_COM_NT_CREATE_ANDX
                        | crate::protocol::SMB_COM_CHECK_DIRECTORY
                        | crate::protocol::SMB_COM_TRANS2
                );
            if !is_probe_miss {
                ctx.metrics.errors.fetch_add(1, Ordering::Relaxed);
            }
            ctx.emit(SmbEvent::smb(
                EventLevel::Debug,
                Some(peer.ip()),
                Some(cmd_name(cmd)),
                None,
                format!("{} -> 0x{:08X}", cmd_name(cmd), reply.status),
                Some("STATUS"),
            ));
        }

        let reply_data: &[u8] = match &reply.data {
            handlers::ReplyData::Inline(v) => v.as_slice(),
            handlers::ReplyData::IoBuf(len) => &conn.io_buf[..*len],
        };

        if let Err(e) = send_smb_reply(
            &mut stream,
            &mut conn.send_buf,
            &hdr,
            &reply.params,
            reply_data,
        ) {
            ctx.metrics.errors.fetch_add(1, Ordering::Relaxed);
            ctx.emit(SmbEvent::smb(
                EventLevel::Warn,
                Some(peer.ip()),
                Some(cmd_name(cmd)),
                None,
                format!("Error enviando respuesta a {}: {}", peer.ip(), e),
                Some("SEND_ERROR"),
            ));
            break;
        }
    }

    ctx.metrics
        .active_connections
        .fetch_sub(1, Ordering::Relaxed);
    if let Ok(mut map) = ctx.metrics.clients.lock() {
        map.remove(&peer);
    }

    ctx.emit(SmbEvent::smb(
        EventLevel::Info,
        Some(peer.ip()),
        None,
        None,
        format!(
            "Conexión cerrada desde {} (solicitudes: {}, leído: {:.2} MB, escrito: {:.2} KB).",
            peer.ip(),
            conn.requests,
            conn.bytes_read as f64 / 1_048_576.0,
            conn.bytes_written as f64 / 1024.0
        ),
        Some("DISCONNECTED"),
    ));
}
