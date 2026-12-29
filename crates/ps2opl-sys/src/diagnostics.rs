use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::Path;

use ps2opl_smb::MetricsSnapshot;

use crate::firewall::{
    check_direct_cable_firewall_rules, check_firewall_rules, check_port_availability,
    FirewallStatus, PortStatus,
};
use crate::fs_manager::{scan_library, DiskStatus};
use crate::network::{
    is_invalid_lan_ip, list_physical_ethernet_adapters, query_adapter_network_category,
    AdapterKind, NetworkAdapter, DIRECT_PS2_PC_IP,
};
use crate::settings::AppSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Ok,
    Warning,
    Error,
    Waiting,
}

impl CheckState {
    pub fn tag(&self) -> &'static str {
        match self {
            CheckState::Ok => "[OK]",
            CheckState::Warning => "[AVISO]",
            CheckState::Error => "[ERROR]",
            CheckState::Waiting => "[ESPERANDO]",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiagnosticItem {
    pub title: String,
    pub state: CheckState,
    pub detail: String,
    pub solution: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DiagnosticReport {
    pub items: Vec<DiagnosticItem>,
}

impl DiagnosticReport {
    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|i| i.state == CheckState::Error)
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        for item in &self.items {
            out.push_str(&format!("{} {}: {}\n", item.state.tag(), item.title, item.detail));
            if let Some(ref sol) = item.solution {
                out.push_str(&format!("    Solución: {}\n", sol));
            }
        }
        out
    }
}

/// Runs all 11 real diagnostic checks against the live host environment and SMB server.
/// Never fakes a connected PS2 — only reports PS2 connected when a real SMB session exists.
pub fn run_diagnostics(
    settings: &AppSettings,
    selected_adapter: Option<&NetworkAdapter>,
    server_running: bool,
    metrics: Option<&MetricsSnapshot>,
) -> DiagnosticReport {
    let mut items = Vec::with_capacity(11);

    // 1. Active network interface
    match selected_adapter {
        Some(a) if a.is_up => {
            items.push(DiagnosticItem {
                title: "Red detectada".to_string(),
                state: CheckState::Ok,
                detail: format!(
                    "{} ({}) - Velocidad: {}",
                    a.friendly_name,
                    a.kind.label(),
                    a.speed_label()
                ),
                solution: None,
            });
        }
        Some(a) => {
            items.push(DiagnosticItem {
                title: "Red detectada".to_string(),
                state: CheckState::Warning,
                detail: format!(
                    "{} ({}) con IP {} detectada, pero el cable aparece desconectado o la PS2 está apagada.",
                    a.friendly_name,
                    a.kind.label(),
                    a.ipv4
                ),
                solution: Some(
                    "Conectá el cable Ethernet y encendé tu PS2 para activar el enlace. Podés iniciar el servidor igualmente y quedará esperando."
                        .to_string(),
                ),
            });
        }
        None => {
            let phys_eths = list_physical_ethernet_adapters();
            let eth_hint = if let Some(eth) = phys_eths.first() {
                format!(
                    "Detectamos tu placa Ethernet '{}' ({}). Si conectás tu PS2 por cable directo, entrá a Configuración y usá 'Configurar cable directo (192.168.0.2)'. Si usás router, verificá el cable o Wi-Fi.",
                    eth.friendly_name,
                    eth.status_summary()
                )
            } else {
                "Conectá la PC al router o a la PS2 mediante cable Ethernet o Wi-Fi y volvé a actualizar la red."
                    .to_string()
            };
            items.push(DiagnosticItem {
                title: "Red detectada".to_string(),
                state: CheckState::Error,
                detail: "No se detectó ningún adaptador Ethernet o Wi-Fi con IP LAN válida.".to_string(),
                solution: Some(eth_hint),
            });
        }
    }

    // 2. Valid LAN IPv4
    match selected_adapter {
        Some(a) if !is_invalid_lan_ip(a.ipv4) => {
            items.push(DiagnosticItem {
                title: "Dirección IPv4 válida".to_string(),
                state: CheckState::Ok,
                detail: format!("IP local {} (Máscara {})", a.ipv4, a.subnet_mask),
                solution: None,
            });
        }
        Some(a) => {
            items.push(DiagnosticItem {
                title: "Dirección IPv4 válida".to_string(),
                state: CheckState::Error,
                detail: format!("La IP detectada ({}) no corresponde a una red LAN válida.", a.ipv4),
                solution: Some(
                    "Verificá la conexión con tu router o seleccioná otro adaptador de red físico."
                        .to_string(),
                ),
            });
        }
        None => {
            items.push(DiagnosticItem {
                title: "Dirección IPv4 válida".to_string(),
                state: CheckState::Error,
                detail: "Sin dirección IPv4 disponible.".to_string(),
                solution: Some("Conectá la PC a la misma red local que la PS2.".to_string()),
            });
        }
    }

    // 3 & 11 (disk check). Games folder & external drive state
    let lib = scan_library(&settings.games_root, settings.games_volume_serial);
    match &lib.disk_status {
        DiskStatus::Ready { drive_kind } => {
            items.push(DiagnosticItem {
                title: "Carpeta de juegos y disco".to_string(),
                state: CheckState::Ok,
                detail: format!("{} ({})", settings.games_root.display(), drive_kind),
                solution: None,
            });
        }
        DiskStatus::Disconnected => {
            items.push(DiagnosticItem {
                title: "Carpeta de juegos y disco".to_string(),
                state: CheckState::Error,
                detail: format!(
                    "La unidad o disco externo de '{}' no está conectado.",
                    settings.games_root.display()
                ),
                solution: Some(
                    "Conectá nuevamente el disco externo USB o seleccioná otra carpeta de juegos."
                        .to_string(),
                ),
            });
        }
        DiskStatus::DriveLetterChanged { detected_drive } => {
            let hint = detected_drive
                .as_deref()
                .map(|d| format!("Detectamos el volumen en la unidad {}.", d))
                .unwrap_or_default();
            items.push(DiagnosticItem {
                title: "Carpeta de juegos y disco".to_string(),
                state: CheckState::Error,
                detail: format!("El disco cambió de letra. {}", hint),
                solution: Some(
                    "Usá el botón 'Seleccionar carpeta de juegos' para apuntar a la nueva letra de unidad."
                        .to_string(),
                ),
            });
        }
        DiskStatus::FolderMissing => {
            items.push(DiagnosticItem {
                title: "Carpeta de juegos y disco".to_string(),
                state: CheckState::Error,
                detail: format!("La carpeta '{}' no existe.", settings.games_root.display()),
                solution: Some(
                    "Creá la estructura estándar o seleccioná una carpeta existente desde la pantalla principal."
                        .to_string(),
                ),
            });
        }
    }

    // 4. Read permissions
    let can_read = settings.games_root.is_dir() && fs::read_dir(&settings.games_root).is_ok();
    items.push(if can_read {
        DiagnosticItem {
            title: "Permisos de lectura".to_string(),
            state: CheckState::Ok,
            detail: "Lectura verificada en la carpeta de juegos.".to_string(),
            solution: None,
        }
    } else {
        DiagnosticItem {
            title: "Permisos de lectura".to_string(),
            state: CheckState::Error,
            detail: "No se pudo leer el contenido de la carpeta de juegos.".to_string(),
            solution: Some(
                "Elegí una carpeta accesible para tu usuario de Windows (por ejemplo C:\\PS2SMB o un disco externo)."
                    .to_string(),
            ),
        }
    });

    // 5. Write permissions when write mode is enabled
    if settings.allow_write {
        let can_write = probe_write_permission(&settings.games_root);
        items.push(if can_write {
            DiagnosticItem {
                title: "Permisos de escritura (CFG y VMC)".to_string(),
                state: CheckState::Ok,
                detail: "Escritura habilitada y verificada correctamente.".to_string(),
                solution: None,
            }
        } else {
            DiagnosticItem {
                title: "Permisos de escritura (CFG y VMC)".to_string(),
                state: CheckState::Error,
                detail: "No se pudo escribir en la carpeta de juegos.".to_string(),
                solution: Some(
                    "Verificá que el disco no esté protegido contra escritura o elegí una carpeta con permisos de escritura para guardar CFG y VMC."
                        .to_string(),
                ),
            }
        });
    } else {
        items.push(DiagnosticItem {
            title: "Permisos de escritura (CFG y VMC)".to_string(),
            state: CheckState::Warning,
            detail: "Modo solo lectura activado por el usuario.".to_string(),
            solution: Some(
                "Activá 'Permitir escritura' si querés guardar configuraciones de juegos (CFG) o usar Virtual Memory Cards (VMC)."
                    .to_string(),
            ),
        });
    }

    // 6. TCP port availability
    let bind_ip = selected_adapter
        .map(|a| a.ipv4)
        .unwrap_or(std::net::Ipv4Addr::LOCALHOST);
    match check_port_availability(bind_ip, settings.smb_port, server_running) {
        PortStatus::Available => {
            items.push(DiagnosticItem {
                title: format!("Puerto TCP {}", settings.smb_port),
                state: CheckState::Ok,
                detail: if server_running {
                    format!("Puerto {} activo por PS2 OPL Server.", settings.smb_port)
                } else {
                    format!("Puerto {} disponible para escuchar.", settings.smb_port)
                },
                solution: None,
            });
        }
        PortStatus::InUseByProcess { pid, process_name } => {
            items.push(DiagnosticItem {
                title: format!("Puerto TCP {}", settings.smb_port),
                state: CheckState::Error,
                detail: format!(
                    "Puerto {} ocupado por '{}' (PID {}).",
                    settings.smb_port, process_name, pid
                ),
                solution: Some(
                    "Cerrá el programa que ocupa ese puerto o elegí otro puerto (por ejemplo 1111) en Configuración y actualizalo en OPL."
                        .to_string(),
                ),
            });
        }
        PortStatus::WindowsExcludedOrBlocked => {
            items.push(DiagnosticItem {
                title: format!("Puerto TCP {}", settings.smb_port),
                state: CheckState::Error,
                detail: format!(
                    "Windows tiene reservado o bloqueado el puerto {} (rango excluido Hyper-V/WinNAT).",
                    settings.smb_port
                ),
                solution: Some(
                    "Cambiá el puerto en Configuración a 1111 o 1025 y configurá el mismo puerto en OPL."
                        .to_string(),
                ),
            });
        }
        PortStatus::Error(err) => {
            items.push(DiagnosticItem {
                title: format!("Puerto TCP {}", settings.smb_port),
                state: CheckState::Error,
                detail: format!("Error comprobando puerto {}: {}", settings.smb_port, err),
                solution: Some("Probá otro puerto en Configuración o reiniciá la red.".to_string()),
            });
        }
    }

    // 7. Server listener status (Dual / UDPFS / SMBv1)
    items.push(if server_running {
        DiagnosticItem {
            title: format!("Servidor ({})", settings.server_mode.short_label()),
            state: CheckState::Ok,
            detail: match settings.server_mode {
                crate::settings::ServerMode::Dual => format!(
                    "Escuchando UDPFS en UDP {} y SMBv1 en {}:{}",
                    settings.udpfs_port, bind_ip, settings.smb_port
                ),
                crate::settings::ServerMode::UdpfsOnly => {
                    format!("Escuchando UDPFS en UDP {} (auto-descubrimiento)", settings.udpfs_port)
                }
                crate::settings::ServerMode::SmbOnly => {
                    format!("Escuchando SMBv1 en {}:{}", bind_ip, settings.smb_port)
                }
            },
            solution: None,
        }
    } else {
        DiagnosticItem {
            title: format!("Servidor ({})", settings.server_mode.short_label()),
            state: CheckState::Warning,
            detail: "El servidor está detenido actualmente.".to_string(),
            solution: Some("Presioná 'INICIAR SERVIDOR' en la pantalla principal.".to_string()),
        }
    });

    // 8. Windows Firewall (TCP SMBv1 + UDP UDPFS + Direct Cable Public-Profile check)
    let base_fw = check_firewall_rules(
        settings.smb_port,
        settings.udpfs_port,
        settings.server_mode.uses_smb(),
        settings.server_mode.uses_udpfs(),
    );
    let direct_fw = check_direct_cable_firewall_rules(
        settings.smb_port,
        settings.udpfs_port,
        settings.server_mode.uses_smb(),
        settings.server_mode.uses_udpfs(),
    );
    let is_direct_eth = selected_adapter
        .map(|a| a.kind == AdapterKind::Ethernet && a.gateway.is_none() && a.ipv4 == DIRECT_PS2_PC_IP)
        .unwrap_or(false);
    let active_cat = selected_adapter
        .filter(|a| a.is_up)
        .and_then(|a| query_adapter_network_category(&a.friendly_name));

    match base_fw {
        FirewallStatus::Configured => {
            if is_direct_eth
                && active_cat.as_deref() == Some("Public")
                && !direct_fw.is_ok()
            {
                items.push(DiagnosticItem {
                    title: "Firewall de Windows (Cable directo)".to_string(),
                    state: CheckState::Warning,
                    detail: "Windows clasificó el cable Ethernet directo como 'Red Pública (Red no identificada)', y la regla actual es solo para perfil Privado.".to_string(),
                    solution: Some(
                        "Andá a Configuración -> Cable Ethernet Directo PC <-> PS2 y presioná 'Configurar cable directo (192.168.0.2)' para permitir tráfico seguro desde la PS2 incluso en Red no identificada."
                            .to_string(),
                    ),
                });
            } else {
                let extra = if direct_fw.is_ok() {
                    " + reglas de cable directo (192.168.0.2)"
                } else {
                    ""
                };
                items.push(DiagnosticItem {
                    title: "Firewall de Windows".to_string(),
                    state: CheckState::Ok,
                    detail: format!(
                        "Reglas activas en perfil Privado (TCP {} / UDP {}){}.",
                        settings.smb_port, settings.udpfs_port, extra
                    ),
                    solution: None,
                });
            }
        }
        other => {
            if is_direct_eth && direct_fw.is_ok() {
                items.push(DiagnosticItem {
                    title: "Firewall de Windows".to_string(),
                    state: CheckState::Ok,
                    detail: format!(
                        "Reglas de cable directo activas para 192.168.0.2 (TCP {} / UDP {}).",
                        settings.smb_port, settings.udpfs_port
                    ),
                    solution: None,
                });
            } else {
                items.push(DiagnosticItem {
                    title: "Firewall de Windows".to_string(),
                    state: CheckState::Error,
                    detail: other.label(),
                    solution: Some(
                        "Presioná 'Configurar Firewall' para crear las reglas entrantes TCP/UDP en perfil Privado (un solo permiso UAC)."
                            .to_string(),
                    ),
                });
            }
        }
    }

    // 9. Share configured
    let share_valid = !settings.share_name.trim().is_empty();
    items.push(if share_valid {
        DiagnosticItem {
            title: format!("Recurso compartido '{}'", settings.share_name),
            state: CheckState::Ok,
            detail: format!(
                "Configurado hacia '{}' (usuario: {}).",
                settings.games_root.display(),
                settings.username
            ),
            solution: None,
        }
    } else {
        DiagnosticItem {
            title: "Recurso compartido".to_string(),
            state: CheckState::Error,
            detail: "El nombre del recurso compartido está vacío.".to_string(),
            solution: Some("Establecé 'games' como nombre del recurso en Configuración.".to_string()),
        }
    });

    // 10. Real ISO read probe
    if let Some(first_game) = lib.games.first() {
        let mut buf = [0u8; 64];
        let read_ok = File::open(&first_game.path)
            .and_then(|mut f| f.read(&mut buf))
            .is_ok();
        items.push(if read_ok {
            DiagnosticItem {
                title: "Prueba de lectura de ISO".to_string(),
                state: CheckState::Ok,
                detail: format!(
                    "Se abrió y leyó correctamente '{}' ({} juegos encontrados).",
                    first_game.name, lib.total_games
                ),
                solution: None,
            }
        } else {
            DiagnosticItem {
                title: "Prueba de lectura de ISO".to_string(),
                state: CheckState::Error,
                detail: format!("No se pudo leer el archivo '{}'.", first_game.name),
                solution: Some(
                    "Verificá que el archivo no esté bloqueado por otro programa o dañado."
                        .to_string(),
                ),
            }
        });
    } else {
        items.push(DiagnosticItem {
            title: "Prueba de lectura de ISO".to_string(),
            state: CheckState::Warning,
            detail: "Todavía no hay archivos .iso/.zso en las carpetas DVD o CD.".to_string(),
            solution: Some(format!(
                "Copiá tus juegos de PS2 (.iso) en '{}\\DVD' (o '{}\\CD' para juegos en CD).",
                settings.games_root.display(),
                settings.games_root.display()
            )),
        });
    }

    // 11. Real PS2 connection status (ONLY from actual SMB connections)
    let active_ips: Vec<String> = metrics
        .map(|m| {
            m.connected_clients
                .iter()
                .map(|c| c.addr.ip().to_string())
                .collect()
        })
        .unwrap_or_default();

    if !active_ips.is_empty() {
        items.push(DiagnosticItem {
            title: "Conexión de PS2".to_string(),
            state: CheckState::Ok,
            detail: format!("PS2 conectada activamente desde: {}", active_ips.join(", ")),
            solution: None,
        });
    } else {
        items.push(DiagnosticItem {
            title: "Conexión de PS2".to_string(),
            state: CheckState::Waiting,
            detail: "Esperando conexión SMB desde Open PS2 Loader.".to_string(),
            solution: Some(
                "Iniciá el servidor, abrí OPL en tu PS2 y entrá a la lista de juegos ETH."
                    .to_string(),
            ),
        });
    }

    DiagnosticReport { items }
}

fn probe_write_permission(root: &Path) -> bool {
    if !root.is_dir() {
        return false;
    }
    let probe_path = root.join(format!(".ps2opl_write_probe_{}.tmp", std::process::id()));
    let created = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_path)
        .is_ok();
    if created {
        let _ = fs::remove_file(&probe_path);
    }
    created
}
