use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crossbeam_channel::unbounded;
use ps2opl_smb::EventCategory;
use ps2opl_udpfs::{UdpfsServerConfig, UdpfsServerHandle, UDPFS_PORT};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut bind_ip: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut port: u16 = UDPFS_PORT;
    let mut root = PathBuf::from(r"C:\PS2SMB");
    let mut read_only = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                if let Some(v) = args.next() {
                    bind_ip = v.parse().expect("Invalid --bind IP");
                }
            }
            "--port" => {
                if let Some(v) = args.next() {
                    port = v.parse().expect("Invalid --port");
                }
            }
            "--root" => {
                if let Some(v) = args.next() {
                    root = PathBuf::from(v);
                }
            }
            "--read-only" => read_only = true,
            _ => {
                eprintln!(
                    "Uso: ps2opl-udpfs-cli [--bind 0.0.0.0] [--port 62966] [--root C:\\PS2SMB] [--read-only]"
                );
                std::process::exit(2);
            }
        }
    }

    let (tx, rx) = unbounded();
    let cfg = UdpfsServerConfig {
        bind_ip,
        port,
        share_root: root,
        allow_write: Arc::new(AtomicBool::new(!read_only)),
        restrict_to_lan: true,
        lan_subnet: None,
        allowed_client_ip: None,
    };

    let _handle = UdpfsServerHandle::start(cfg, Some(tx)).expect("No se pudo iniciar UDPFS");

    for ev in rx {
        let cat = match ev.category {
            EventCategory::Smb => "UDPFS",
            EventCategory::Files => "FILES",
        };
        println!(
            "[{}] [{}] {}",
            ev.timestamp.format("%H:%M:%S"),
            cat,
            ev.message
        );
    }
}
