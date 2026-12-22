use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crossbeam_channel::unbounded;
use ps2opl_smb::{EventCategory, SmbServerConfig, SmbServerHandle};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut bind_ip: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut port: u16 = 1024;
    let mut share_name = "games".to_string();
    let mut share_root = PathBuf::from(r"C:\PS2SMB");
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
            "--share" => {
                if let Some(v) = args.next() {
                    share_name = v;
                }
            }
            "--root" => {
                if let Some(v) = args.next() {
                    share_root = PathBuf::from(v);
                }
            }
            "--read-only" => read_only = true,
            _ => {
                eprintln!(
                    "Uso: ps2opl-smb-cli [--bind IP] [--port 1024] [--share games] [--root C:\\PS2SMB] [--read-only]"
                );
                std::process::exit(2);
            }
        }
    }

    let (tx, rx) = unbounded();
    let cfg = SmbServerConfig {
        bind_ip,
        port,
        share_name,
        share_root,
        allow_write: Arc::new(AtomicBool::new(!read_only)),
        restrict_to_lan: true,
        lan_subnet: None,
        allowed_client_ip: None,
        credentials: None,
    };

    let _handle = SmbServerHandle::start(cfg, Some(tx)).expect("No se pudo iniciar el servidor SMBv1");

    for ev in rx {
        let cat = match ev.category {
            EventCategory::Smb => "SMB",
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
