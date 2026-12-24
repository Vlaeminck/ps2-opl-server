use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ps2opl_udpfs::protocol::*;
use ps2opl_udpfs::udprdma::*;
use ps2opl_udpfs::{UdpfsServerConfig, UdpfsServerHandle};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("ps2opl_udpfs_{}_{}", tag, nanos));
    fs::create_dir_all(p.join("DVD")).unwrap();
    fs::create_dir_all(p.join("CFG")).unwrap();
    fs::create_dir_all(p.join("VMC")).unwrap();
    p
}

struct UdpfsTestClient {
    sock: UdpSocket,
    server_addr: SocketAddr,
    tx_seq: u16,
    rx_expected: u16,
}

impl UdpfsTestClient {
    fn new(server_port: u16) -> Self {
        let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        Self {
            sock,
            server_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), server_port),
            tx_seq: 0,
            rx_expected: 0,
        }
    }

    fn discover(&mut self) -> u16 {
        let mut pkt = [0u8; 6];
        pkt[0..2].copy_from_slice(
            &BaseHeader {
                packet_type: PT_DISCOVERY,
                seq_nr: 0,
            }
            .pack(),
        );
        pkt[2..6].copy_from_slice(
            &DiscHeader {
                service_id: UDPRDMA_SVC_UDPFS,
                port: 0,
            }
            .pack(),
        );
        self.sock.send_to(&pkt, self.server_addr).unwrap();
        let mut buf = [0u8; 64];
        let (n, _) = self.sock.recv_from(&mut buf).unwrap();
        assert_eq!(n, 6);
        let h = BaseHeader::unpack(&buf).unwrap();
        assert_eq!(h.packet_type, PT_INFORM);
        assert_eq!(h.seq_nr, 1);
        let d = DiscHeader::unpack(&buf[2..]).unwrap();
        assert_eq!(d.service_id, UDPRDMA_SVC_UDPFS);
        d.port
    }

    fn send_ack(&self, ack_seq: u16, is_ack: bool) {
        let mut pkt = [0u8; 6];
        pkt[0..2].copy_from_slice(
            &BaseHeader {
                packet_type: PT_DATA,
                seq_nr: self.tx_seq,
            }
            .pack(),
        );
        pkt[2..6].copy_from_slice(
            &DataHeader {
                seq_nr_ack: ack_seq,
                flags: if is_ack { DF_ACK } else { 0 },
                hdr_word_count: 0,
                data_byte_count: 0,
            }
            .pack(),
        );
        self.sock.send_to(&pkt, self.server_addr).unwrap();
    }

    fn send_req(&mut self, payload: &[u8]) {
        let padded = (payload.len() + 3) & !3;
        let mut pkt = Vec::with_capacity(6 + padded);
        pkt.extend_from_slice(
            &BaseHeader {
                packet_type: PT_DATA,
                seq_nr: self.tx_seq,
            }
            .pack(),
        );
        pkt.extend_from_slice(
            &DataHeader {
                seq_nr_ack: seq_prev(self.rx_expected),
                flags: DF_ACK | DF_FIN,
                hdr_word_count: 0,
                data_byte_count: padded as u16,
            }
            .pack(),
        );
        pkt.extend_from_slice(payload);
        pkt.resize(6 + padded, 0);
        self.sock.send_to(&pkt, self.server_addr).unwrap();
        self.tx_seq = seq_next(self.tx_seq);

        // Consume Immediate ACK from server
        let mut buf = [0u8; 64];
        let (n, _) = self.sock.recv_from(&mut buf).unwrap();
        assert!(n >= 6);
        let dh = DataHeader::unpack(&buf[2..]).unwrap();
        assert_eq!(dh.data_byte_count, 0);
        assert_ne!(dh.flags & DF_ACK, 0);
    }

    /// Receives a full single- or multi-packet UDPRDMA reply (header + raw data)
    /// and sends window/final ACKs just like PS2 IOP's udprdma_recv().
    fn recv_reply(&mut self, drop_seq_once: Option<u16>) -> (Vec<u8>, Vec<u8>) {
        let mut app_hdr = Vec::new();
        let mut data = Vec::new();
        let mut buf = [0u8; 2048];
        let mut dropped = false;
        let mut in_win = 0usize;

        loop {
            let (n, _) = self.sock.recv_from(&mut buf).unwrap();
            let h = BaseHeader::unpack(&buf[..n]).unwrap();
            let dh = DataHeader::unpack(&buf[2..n]).unwrap();
            if dh.payload_bytes() == 0 {
                continue;
            }

            // Simulate packet loss once to test Go-Back-N NACK recovery!
            if !dropped && drop_seq_once == Some(h.seq_nr) {
                dropped = true;
                continue;
            }

            if h.seq_nr != self.rx_expected {
                // Send NACK asking server to retransmit from rx_expected
                self.send_ack(self.rx_expected, false);
                continue;
            }

            let hlen = dh.hdr_bytes();
            let dlen = dh.data_byte_count as usize;
            if hlen > 0 && app_hdr.is_empty() {
                app_hdr.extend_from_slice(&buf[6..6 + hlen]);
            }
            data.extend_from_slice(&buf[6 + hlen..6 + hlen + dlen]);

            let last_got = h.seq_nr;
            self.rx_expected = seq_next(self.rx_expected);
            in_win += 1;

            if (dh.flags & DF_FIN) != 0 {
                self.send_ack(last_got, true);
                break;
            } else if in_win >= 4 {
                self.send_ack(last_got, true);
                in_win = 0;
            }
        }
        (app_hdr, data)
    }

    fn open(&mut self, path: &str, is_dir: bool, flags: u16) -> i32 {
        let mut req = Vec::new();
        req.push(MSG_OPEN_REQ);
        req.push(if is_dir { 1 } else { 0 });
        req.extend_from_slice(&flags.to_le_bytes());
        req.extend_from_slice(&0i32.to_le_bytes());
        req.extend_from_slice(path.as_bytes());
        req.push(0);
        self.send_req(&req);
        let (_, body) = self.recv_reply(None);
        assert_eq!(body[0], MSG_OPEN_REPLY);
        i32::from_le_bytes(body[4..8].try_into().unwrap())
    }
}

#[test]
fn test_udpfs_full_lifecycle_discovery_read_nack_write_handoff_and_sandbox() {
    let root = temp_dir("full");
    let iso_bytes: Vec<u8> = (0..(48 * 1024)).map(|i| ((i * 13) % 251) as u8).collect();
    fs::write(root.join("DVD").join("Game1.iso"), &iso_bytes).unwrap();

    let allow_write = Arc::new(AtomicBool::new(true));
    let server = UdpfsServerHandle::start(
        UdpfsServerConfig {
            bind_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: 0,
            share_root: root.clone(),
            allow_write: Arc::clone(&allow_write),
            restrict_to_lan: true,
            lan_subnet: None,
            allowed_client_ip: None,
        },
        None,
    )
    .unwrap();
    let port = server.bound_addr.port();

    let mut cli = UdpfsTestClient::new(port);

    // 1. Auto-discovery (reserved field == 0 per udprdma_packet.h)
    assert_eq!(cli.discover(), 0);

    // 2. Sandbox rejects path traversal
    assert_eq!(cli.open("/../outside.txt", false, PS2_O_RDONLY), ERR_EACCES);

    // 3. Directory listing (DOPEN + DREAD)
    let dh = cli.open("/DVD", true, 0);
    assert!(dh > 0);
    let mut dreq = [0u8; 8];
    dreq[0] = MSG_DREAD_REQ;
    dreq[4..8].copy_from_slice(&dh.to_le_bytes());
    cli.send_req(&dreq);
    let (_, drep) = cli.recv_reply(None);
    assert_eq!(drep[0], MSG_DREAD_REPLY);
    assert_eq!(i32::from_le_bytes(drep[4..8].try_into().unwrap()), 1);
    assert!(String::from_utf8_lossy(&drep[48..]).contains("Game1.iso"));

    // 4. Open ISO and multi-packet 32 KiB BREAD with simulated packet drop (Go-Back-N NACK recovery!)
    let iso_h = cli.open("/DVD/Game1.iso", false, PS2_O_RDONLY);
    assert!(iso_h > 0);

    let mut breq = [0u8; 16];
    breq[0] = MSG_BREAD_REQ;
    breq[2..4].copy_from_slice(&64u16.to_le_bytes()); // 64 sectors = 32 KiB
    breq[4..8].copy_from_slice(&iso_h.to_le_bytes());
    breq[8..12].copy_from_slice(&16u32.to_le_bytes()); // start sector 16 (offset 8192)
    cli.send_req(&breq);
    let drop_target = seq_next(seq_next(cli.rx_expected));
    let (hdr, raw) = cli.recv_reply(Some(drop_target));
    assert_eq!(hdr[0], MSG_RESULT_REPLY);
    let got_len = i32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
    assert_eq!(got_len, 32 * 1024);
    assert_eq!(&raw[..got_len], &iso_bytes[8192..8192 + 32 * 1024]);

    // 5. Simulate IOP reset handoff (new client re-discovers and reads pre-opened `iso_h` with seq=0!)
    let mut cli_ingame = UdpfsTestClient::new(port);
    assert_eq!(cli_ingame.discover(), 0);
    cli_ingame.send_req(&breq);
    let (hdr2, raw2) = cli_ingame.recv_reply(None);
    assert_eq!(i32::from_le_bytes(hdr2[4..8].try_into().unwrap()) as usize, 32 * 1024);
    assert_eq!(&raw2[..32 * 1024], &iso_bytes[8192..8192 + 32 * 1024]);

    // 6. Write CFG via OPEN (O_CREAT|O_TRUNC|O_WRONLY) + WRITE_REQ + inline WRITE_DATA
    let cfg_h = cli_ingame.open(
        "/CFG/SLPS_256.75.cfg",
        false,
        PS2_O_WRONLY | PS2_O_CREAT | PS2_O_TRUNC,
    );
    assert!(cfg_h > 0);
    let cfg_text = b"CfgVersion=8\nTitle=UDPFS Test\n";
    let mut wreq = Vec::new();
    wreq.extend_from_slice(&[MSG_WRITE_REQ, 0, 0, 0]);
    wreq.extend_from_slice(&cfg_h.to_le_bytes());
    wreq.extend_from_slice(&(cfg_text.len() as u32).to_le_bytes());
    // Inline WRITE_DATA chunk 0/1
    wreq.extend_from_slice(&[MSG_WRITE_DATA, 0]);
    wreq.extend_from_slice(&0u16.to_le_bytes());
    wreq.extend_from_slice(&(cfg_text.len() as u16).to_le_bytes());
    wreq.extend_from_slice(&1u16.to_le_bytes());
    wreq.extend_from_slice(cfg_text);
    cli_ingame.send_req(&wreq);
    let (_, wdone) = cli_ingame.recv_reply(None);
    assert_eq!(wdone[0], MSG_WRITE_DONE);
    assert_eq!(
        i32::from_le_bytes(wdone[4..8].try_into().unwrap()) as usize,
        cfg_text.len()
    );
    assert_eq!(fs::read(root.join("CFG").join("SLPS_256.75.cfg")).unwrap(), cfg_text);

    // 7. Read-only mode blocks writes
    allow_write.store(false, Ordering::SeqCst);
    assert_eq!(
        cli_ingame.open("/CFG/denied.cfg", false, PS2_O_WRONLY | PS2_O_CREAT),
        ERR_EACCES
    );

    let m = server.metrics();
    assert!(m.bytes_read >= 64 * 1024);
    assert!(m.bytes_written >= cfg_text.len() as u64);

    server.stop();
    let _ = fs::remove_dir_all(&root);
}
