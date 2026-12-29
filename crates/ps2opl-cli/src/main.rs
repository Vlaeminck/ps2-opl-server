mod discovery;
mod linux_net;
mod ui;
mod win_net;
mod wizard;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use crossbeam_channel::{unbounded, RecvTimeoutError};
use ps2opl_smb::{EventCategory, EventLevel, SmbServerConfig, SmbServerHandle};
use ps2opl_udpfs::{UdpfsServerConfig, UdpfsServerHandle, UDPFS_PORT};

use discovery::{
    check_linux_firewall_hint, detect_local_ipv4s, ensure_opl_folders, inspect_candidate,
    sanitize_user_path, StorageOrigin,
};
use linux_net::set_linux_wifi_enabled;
use ui::Theme;
use wizard::{run_wizard, CliMode};

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn handle_unix_signal(_sig: i32) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
fn install_signal_handlers() {
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    unsafe {
        let _ = signal(SIGINT, handle_unix_signal);
        let _ = signal(SIGTERM, handle_unix_signal);
    }
}

#[cfg(not(unix))]
fn install_signal_handlers() {}

fn print_help(theme: &Theme) {
    theme.print_banner();
    println!(
        "\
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
    --no-color             Desactivar colores ANSI (ideal para logs en systemd)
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
    let mut no_color = false;
    let mut want_help = false;
    let mut want_version = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => want_help = true,
            "-v" | "--version" => want_version = true,
            "--no-color" => no_color = true,
            "--wizard" => force_wizard = true,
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
            "--read-only" => allow_write = false,
            other => {
                eprintln!(
                    "Opción desconocida: '{}'. Usá --help para ver las opciones.",
                    other
                );
                std::process::exit(1);
            }
        }
        i += 1;
    }

    let theme = Theme::detect(no_color);

    if want_version {
        println!("ps2opl-cli v2.0.0 (UDPFS + SMBv1) · by Vlaeminck");
        return;
    }
    if want_help {
        print_help(&theme);
        return;
    }

    theme.print_banner();
    install_signal_handlers();

    // Launch interactive Plug & Play wizard when no --root was provided
    let mut wifi_disabled_temporarily = false;
    let root_path = match root {
        Some(p) if !force_wizard => p,
        _ => match run_wizard(&theme) {
            Ok(choice) => {
                mode = choice.mode;
                allow_write = choice.allow_write;
                wifi_disabled_temporarily = choice.wifi_disabled_temporarily;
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
                "  {gr}✓{r} Carpetas OPL creadas en {w}{}{r}: {}",
                root_path.display(),
                created.join(", "),
                gr = theme.green(),
                w = theme.white(),
                r = theme.reset()
            );
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!(
                "  {rd}✗ No se pudo acceder o crear la carpeta {}: {}{r}",
                root_path.display(),
                e,
                rd = theme.red(),
                r = theme.reset()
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
                    "  {rd}✗ No se pudo iniciar UDPFS en {}:{}: {}{r}",
                    bind_ip,
                    udpfs_port,
                    e,
                    rd = theme.red(),
                    r = theme.reset()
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
                    "  {rd}✗ No se pudo iniciar SMBv1 en {}:{}: {}{r}",
                    bind_ip,
                    smb_port,
                    e,
                    rd = theme.red(),
                    r = theme.reset()
                );
                std::process::exit(1);
            }
        }
    } else {
        None
    };

    let r = theme.reset();
    let b = theme.bold();

    // Styled Active Server Card
    theme.print_section_top("SERVIDOR ACTIVO · LISTO PARA PLAYSTATION 2");
    theme.print_kv(
        "Estado:",
        &format!(
            "{gr}{b}● ESCUCHANDO{r} {m}(Ctrl+C para detener){r}",
            gr = theme.green(),
            m = theme.muted()
        ),
    );
    theme.print_kv(
        "Carpeta:",
        &format!("{w}{}{r}", root_path.display(), w = theme.white()),
    );
    theme.print_kv(
        "Biblioteca:",
        &format!(
            "{w}{b}{} juegos{r} {m}({} DVD · {} CD · {} VMC){r}",
            lib.total_games(),
            lib.dvd_count,
            lib.cd_count,
            lib.vmc_count,
            w = theme.white(),
            m = theme.muted()
        ),
    );
    theme.print_kv(
        "Motor:",
        &format!("{cy}{}{r}", mode.label(), cy = theme.ps2_cyan()),
    );
    theme.print_kv(
        "Escritura:",
        &if allow_write {
            format!("{gr}ACTIVADA{r} {m}(CFG / VMC){r}", gr = theme.green(), m = theme.muted())
        } else {
            format!("{yl}SOLO LECTURA{r}", yl = theme.yellow())
        },
    );
    if !local_ips.is_empty() {
        let ips_str: Vec<String> = local_ips
            .iter()
            .map(|(ifname, ip)| format!("{} ({})", ip, ifname))
            .collect();
        theme.print_kv(
            "IPs LAN:",
            &format!("{cy}{b}{}{r}", ips_str.join(" · "), cy = theme.ps2_cyan()),
        );
    }
    if mode.uses_udpfs() {
        theme.print_kv(
            "OPL UDPFS:",
            &format!(
                "{gr}Auto-descubrimiento UDP {udpfs_port}{r} {m}(sin configurar IP){r}",
                gr = theme.green(),
                m = theme.muted()
            ),
        );
    }
    if mode.uses_smb() {
        let primary_ip = local_ips
            .first()
            .map(|(_, ip)| ip.to_string())
            .unwrap_or_else(|| "<IP de esta PC>".to_string());
        theme.print_kv(
            "OPL SMBv1:",
            &format!(
                "{w}{primary_ip}:{smb_port}{r} {m}· Share:{r} {w}{share_name}{r} {m}· User:{r} {w}guest{r}",
                w = theme.white(),
                m = theme.muted()
            ),
        );
    }

    if let Some(ufw_cmd) = check_linux_firewall_hint(
        mode.uses_udpfs().then_some(udpfs_port),
        mode.uses_smb().then_some(smb_port),
    ) {
        theme.print_kv(
            "Firewall:",
            &format!("{yl}UFW activo → {w}{ufw_cmd}{r}", yl = theme.yellow(), w = theme.white()),
        );
    }
    theme.print_section_bottom();

    println!();
    println!(
        "  {cy}{b}CONSOLA EN TIEMPO REAL{r} {m}(esperando conexión de tu PS2...){r}",
        cy = theme.ps2_cyan(),
        m = theme.muted()
    );
    println!(
        "  {bd}────────────────────────────────────────────────────────────────────{r}",
        bd = theme.border()
    );
    let _ = std::io::stdout().flush();

    while !STOP_REQUESTED.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(ev) => {
                if ev.level == EventLevel::Debug {
                    continue;
                }
                let ts = Local::now().format("%H:%M:%S");
                let color = match ev.level {
                    EventLevel::Success => theme.green(),
                    EventLevel::Warn => theme.yellow(),
                    EventLevel::Error => theme.red(),
                    EventLevel::Info => theme.ps2_cyan(),
                    EventLevel::Debug => theme.muted(),
                };
                let cat = match ev.category {
                    EventCategory::Smb => "SMB",
                    EventCategory::Files => "FILES",
                };
                println!(
                    "  {m}[{ts}]{r} {color}[{cat}]{r} {w}{}{r}",
                    ev.message,
                    m = theme.muted(),
                    w = theme.white()
                );
                let _ = std::io::stdout().flush();
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    println!();
    println!(
        "  {yl}Deteniendo servidor...{r}",
        yl = theme.yellow(),
        r = theme.reset()
    );
    drop(_udpfs_handle);
    drop(_smb_handle);

    if wifi_disabled_temporarily {
        match set_linux_wifi_enabled(true) {
            Ok(()) => println!(
                "  {gr}✓{r} Wi-Fi reactivado automáticamente.",
                gr = theme.green(),
                r = theme.reset()
            ),
            Err(e) => println!(
                "  {yl}! No se pudo reactivar el Wi-Fi automáticamente ({e}). Reactivalo desde tu ícono de red.{r}",
                yl = theme.yellow(),
                r = theme.reset()
            ),
        }
    }
    let _ = std::io::stdout().flush();
}
