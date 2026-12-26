mod discovery;
mod wizard;

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use chrono::Local;
use crossbeam_channel::unbounded;
use ps2opl_smb::{EventCategory, EventLevel, SmbServerConfig, SmbServerHandle};
use ps2opl_udpfs::{UdpfsServerConfig, UdpfsServerHandle, UDPFS_PORT};

use discovery::{
    check_linux_firewall_hint, detect_local_ipv4s, ensure_opl_folders, inspect_candidate,
    sanitize_user_path, StorageOrigin,
};
use wizard::{run_wizard, CliMode};

fn print_help() {
    println!(
        "\
PS2 OPL Server CLI v2.0 (by Vlaeminck)
Servidor Dual nativo en Rust (UDPFS Ultra-Rápido + SMBv1) para PlayStation 2 / OPL

USO:
  ps2opl-cli                      Inicia el asistente interactivo Plug & Play
  ps2opl-cli --root <CARPETA>     Inicia directo sin preguntas (ideal para scripts / systemd)

OPCIONES:
  --root <RUTA>          Carpeta de juegos (ej. /media/usuario/PS2USB o C:\\PS2SMB)
  --mode <MODO>          dual (defecto) | udpfs | smb
  --udpfs-port <PUERTO>  Puerto UDP para UDPFS (defecto: 62966)
  --smb-port <PUERTO>    Puerto TCP para SMBv1 (defecto: 1024)
  --share <NOMBRE>       Nombre del recurso SMBv1 (defecto: games)
  --bind <IP>            IP local de escucha (defecto: 0.0.0.0)
  --ps2-ip <IP>          Restringir conexiones únicamente a la IP de tu PS2
  --read-only            Desactivar escritura (impide guardar CFG y VMC)
  --wizard               Forzar asistente interactivo
  -h, --help             Mostrar esta ayuda
  -v, --version          Mostrar versión

EJEMPLOS:
  ps2opl-cli
  ps2opl-cli --root /media/tom/PS2USB
  ps2opl-cli --root ~/PS2SMB --mode udpfs
  ps2opl-cli --root /mnt/hdd/PS2SMB --mode dual --ps2-ip 192.168.0.10"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut root: Option<PathBuf> = None;
    let mut mode = CliMode::Dual;
    let mut udpfs_port: u16 = UDPFS_PORT;
    let mut smb_port: u16 = 1024;
    let mut share_name = "games".to_string();
    let mut bind_ip: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut allow_write = true;
    let mut allowed_client_ip: Option<Ipv4Addr> = None;
    let mut force_wizard = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "-v" | "--version" => {
                println!("ps2opl-cli v2.0.0 (UDPFS + SMBv1)");
                return;
            }
            "--wizard" => {
                force_wizard = true;
            }
            "--root" if i + 1 < args.len() => {
                root = Some(sanitize_user_path(&args[i + 1]));
                i += 1;
            }
            "--mode" if i + 1 < args.len() => {
                mode = match args[i + 1].to_lowercase().as_str() {
                    "dual" | "both" => CliMode::Dual,
                    "udpfs" => CliMode::UdpfsOnly,
                    "smb" | "smbv1" => CliMode::SmbOnly,
                    other => {
                        eprintln!("Modo inválido '{}'. Usá: dual, udpfs o smb.", other);
                        std::process::exit(1);
                    }
                };
                i += 1;
            }
            "--udpfs-port" if i + 1 < args.len() => {
                udpfs_port = args[i + 1].parse().unwrap_or_else(|_| {
                    eprintln!("Puerto UDPFS inválido: {}", args[i + 1]);
                    std::process::exit(1);
                });
                i += 1;
            }
            "--smb-port" | "--port" if i + 1 < args.len() => {
                smb_port = args[i + 1].parse().unwrap_or_else(|_| {
                    eprintln!("Puerto SMB inválido: {}", args[i + 1]);
                    std::process::exit(1);
                });
                i += 1;
            }
            "--share" if i + 1 < args.len() => {
                share_name = args[i + 1].clone();
                i += 1;
            }
            "--bind" if i + 1 < args.len() => {
                bind_ip = args[i + 1].parse().unwrap_or_else(|_| {
                    eprintln!("Dirección --bind inválida: {}", args[i + 1]);
                    std::process::exit(1);
                });
                i += 1;
            }
            "--ps2-ip" if i + 1 < args.len() => {
                allowed_client_ip = Some(args[i + 1].parse().unwrap_or_else(|_| {
                    eprintln!("IP de PS2 inválida: {}", args[i + 1]);
                    std::process::exit(1);
                }));
                i += 1;
            }
            "--read-only" => {
                allow_write = false;
            }
            other => {
                eprintln!("Opción desconocida: '{}'. Usá --help para ver las opciones.", other);
                std::process::exit(1);
            }
        }
        i += 1;
    }

    // Launch interactive Plug & Play wizard when no --root was provided
    let root_path = match root {
        Some(p) if !force_wizard => p,
        _ => match run_wizard() {
            Ok(choice) => {
                mode = choice.mode;
                allow_write = choice.allow_write;
                choice.root
            }
            Err(e) => {
                eprintln!("Error en el asistente interactivo: {}", e);
                std::process::exit(1);
            }
        },
    };

    // Prepare DVD / CD / VMC / CFG / ART folders cleanly
    match ensure_opl_folders(&root_path) {
        Ok(created) if !created.is_empty() => {
            println!(
                "[FILES] Carpetas OPL creadas en {}: {}",
                root_path.display(),
                created.join(", ")
            );
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!(
                "[ERROR] No se pudo acceder o crear la carpeta {}: {}",
                root_path.display(),
                e
            );
            std::process::exit(1);
        }
    }

    let lib = inspect_candidate(root_path.clone(), StorageOrigin::Local);
    let local_ips = detect_local_ipv4s();
    let allow_write_flag = Arc::new(AtomicBool::new(allow_write));
    let (tx, rx) = unbounded();

    let _udpfs_handle = if mode.uses_udpfs() {
        match UdpfsServerHandle::start(
            UdpfsServerConfig {
                bind_ip,
                port: udpfs_port,
                share_root: root_path.clone(),
                allow_write: Arc::clone(&allow_write_flag),
                restrict_to_lan: true,
                lan_subnet: None,
                allowed_client_ip,
            },
            Some(tx.clone()),
        ) {
            Ok(h) => Some(h),
            Err(e) => {
                eprintln!(
                    "[ERROR] No se pudo iniciar UDPFS en {}:{}: {}",
                    bind_ip, udpfs_port, e
                );
                std::process::exit(1);
            }
        }
    } else {
        None
    };

    let _smb_handle = if mode.uses_smb() {
        match SmbServerHandle::start(
            SmbServerConfig {
                bind_ip,
                port: smb_port,
                share_name: share_name.clone(),
                share_root: root_path.clone(),
                allow_write: Arc::clone(&allow_write_flag),
                restrict_to_lan: true,
                lan_subnet: None,
                allowed_client_ip,
                credentials: None,
            },
            Some(tx.clone()),
        ) {
            Ok(h) => Some(h),
            Err(e) => {
                eprintln!(
                    "[ERROR] No se pudo iniciar SMBv1 en {}:{}: {}",
                    bind_ip, smb_port, e
                );
                std::process::exit(1);
            }
        }
    } else {
        None
    };

    // Startup Summary Banner
    println!("------------------------------------------------------------");
    println!("  PS2 OPL Server CLI v2.0 — ACTIVO");
    println!("------------------------------------------------------------");
    println!("  Carpeta:    {}", root_path.display());
    println!(
        "  Biblioteca: {} juegos ({} DVD, {} CD, {} VMC)",
        lib.total_games(),
        lib.dvd_count,
        lib.cd_count,
        lib.vmc_count
    );
    println!("  Motor:      {}", mode.label());
    println!(
        "  Escritura:  {}",
        if allow_write {
            "ACTIVADA (CFG / VMC)"
        } else {
            "SOLO LECTURA"
        }
    );
    if !local_ips.is_empty() {
        let ips_str: Vec<String> = local_ips
            .iter()
            .map(|(ifname, ip)| format!("{} ({})", ip, ifname))
            .collect();
        println!("  IPs LAN:    {}", ips_str.join(" · "));
    }
    if mode.uses_udpfs() {
        println!(
            "  OPL UDPFS:  Auto-descubrimiento en UDP {} (sin configurar IP)",
            udpfs_port
        );
    }
    if mode.uses_smb() {
        let primary_ip = local_ips
            .first()
            .map(|(_, ip)| ip.to_string())
            .unwrap_or_else(|| "<IP de esta PC>".to_string());
        println!(
            "  OPL SMBv1:  IP={} | Puerto={} | Share={} | User=guest | Pass=(vacío)",
            primary_ip, smb_port, share_name
        );
    }

    if let Some(ufw_cmd) = check_linux_firewall_hint(
        mode.uses_udpfs().then_some(udpfs_port),
        mode.uses_smb().then_some(smb_port),
    ) {
        println!();
        println!("  [!] Firewall UFW detectado activo. Si la PS2 no conecta, ejecutá:");
        println!("      {}", ufw_cmd);
    }

    println!("------------------------------------------------------------");
    println!("  Esperando conexión de tu PS2... (Ctrl+C para detener)");
    println!();

    for ev in rx.iter() {
        if ev.level == EventLevel::Debug {
            continue;
        }
        let ts = Local::now().format("%H:%M:%S");
        let color = match ev.level {
            EventLevel::Success => "\x1b[32m",
            EventLevel::Warn => "\x1b[33m",
            EventLevel::Error => "\x1b[31m",
            EventLevel::Info => "\x1b[36m",
            EventLevel::Debug => "\x1b[90m",
        };
        let reset = "\x1b[0m";
        let cat = match ev.category {
            EventCategory::Smb => "SMB",
            EventCategory::Files => "FILES",
        };
        println!("{}[{}] [{}] {}{}", color, ts, cat, ev.message, reset);
    }
}
