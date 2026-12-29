use std::io::{self, Write};
use std::path::PathBuf;

use crate::discovery::{
    detect_local_ipv4s, discover_candidates, inspect_candidate, sanitize_user_path, StorageOrigin,
};
use crate::linux_net::{
    inspect_linux_network, set_linux_wifi_enabled, setup_ps2_ethernet_profile,
};
use crate::ui::Theme;
use crate::win_net::{inspect_windows_network, setup_windows_direct_ethernet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliMode {
    Dual,
    UdpfsOnly,
    SmbOnly,
}

impl CliMode {
    pub fn label(self) -> &'static str {
        match self {
            CliMode::Dual => "Dual (UDPFS Ultra-Rápido + SMBv1)",
            CliMode::UdpfsOnly => "Solo UDPFS Ultra-Rápido (UDP 62966)",
            CliMode::SmbOnly => "Solo SMBv1 Clásico (TCP 1024)",
        }
    }

    pub fn uses_udpfs(self) -> bool {
        matches!(self, CliMode::Dual | CliMode::UdpfsOnly)
    }

    pub fn uses_smb(self) -> bool {
        matches!(self, CliMode::Dual | CliMode::SmbOnly)
    }
}

pub struct WizardChoice {
    pub root: PathBuf,
    pub mode: CliMode,
    pub allow_write: bool,
    pub wifi_disabled_temporarily: bool,
}

fn read_line(prompt: &str) -> io::Result<String> {
    print!("{}", prompt);
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

pub fn run_wizard(theme: &Theme) -> io::Result<WizardChoice> {
    let r = theme.reset();
    let b = theme.bold();

    // Detect whether OS-specific Ethernet Step 4/4 applies (Linux nmcli or Windows physical Ethernet)
    let initial_ips = detect_local_ipv4s();
    let linux_net = inspect_linux_network(&initial_ips);
    let has_linux_net_step = linux_net.has_nmcli && linux_net.ethernet_dev.is_some();
    let win_net = inspect_windows_network(1024, 62966);
    let has_win_net_step = !has_linux_net_step && win_net.ethernet_name.is_some();
    let total_steps = if has_linux_net_step || has_win_net_step {
        4
    } else {
        3
    };

    // Step 1: Auto-detect mounted USB drives & local PS2SMB folders
    let candidates = discover_candidates();

    theme.print_section_top(&format!(
        "PASO 1/{total_steps} · BIBLIOTECA DE JUEGOS Y DISCOS USB"
    ));
    println!("  {bd}│{r}", bd = theme.border());

    for (idx, c) in candidates.iter().enumerate() {
        let is_rec = idx == 0 && (c.total_games() > 0 || c.has_opl_layout);
        let badge_color = if c.total_games() > 0 {
            theme.green()
        } else if c.has_opl_layout {
            theme.ps2_cyan()
        } else {
            theme.muted()
        };
        let rec_tag = if is_rec {
            format!(" {gr}{b}[Recomendado]{r}", gr = theme.green())
        } else {
            String::new()
        };
        println!(
            "  {bd}│{r}   {cy}{b}[{n}]{r} {w}{path}{r}  {bc}({summary}){r}{rec}",
            bd = theme.border(),
            cy = theme.ps2_cyan(),
            n = idx + 1,
            w = theme.white(),
            path = c.path.display(),
            bc = badge_color,
            summary = c.summary(),
            rec = rec_tag
        );
    }

    let manual_idx = candidates.len() + 1;
    println!(
        "  {bd}│{r}   {cy}{b}[{n}]{r} {m}Escribir o arrastrar otra carpeta manualmente...{r}",
        bd = theme.border(),
        cy = theme.ps2_cyan(),
        n = manual_idx,
        m = theme.muted()
    );
    println!("  {bd}│{r}", bd = theme.border());
    theme.print_section_bottom();

    let default_idx = if candidates.is_empty() { manual_idx } else { 1 };
    let root = loop {
        let prompt = format!(
            "  {cy}❯{r} Elegí una opción {m}[{default_idx}]{r}: ",
            cy = theme.ps2_cyan(),
            m = theme.muted()
        );
        let input = read_line(&prompt)?;
        let chosen = if input.is_empty() {
            default_idx
        } else {
            match input.parse::<usize>() {
                Ok(n) if n >= 1 && n <= manual_idx => n,
                _ => {
                    let maybe_path = sanitize_user_path(&input);
                    if !maybe_path.as_os_str().is_empty()
                        && (maybe_path.is_dir() || input.contains('/') || input.contains('\\'))
                    {
                        break maybe_path;
                    }
                    println!(
                        "  {rd}✗ Opción inválida.{r} Elegí un número entre 1 y {manual_idx}.",
                        rd = theme.red()
                    );
                    continue;
                }
            }
        };

        if chosen == manual_idx {
            println!(
                "  {m}Tip: podés arrastrar la carpeta del pendrive o disco directo aquí.{r}",
                m = theme.muted()
            );
            let raw = read_line(&format!(
                "  {cy}❯{r} Ruta de la carpeta de juegos: ",
                cy = theme.ps2_cyan()
            ))?;
            let path = sanitize_user_path(&raw);
            if path.as_os_str().is_empty() {
                println!("  {rd}✗ La ruta no puede quedar vacía.{r}", rd = theme.red());
                continue;
            }
            let info = inspect_candidate(path.clone(), StorageOrigin::Local);
            println!(
                "  {gr}✓{r} Seleccionado: {w}{}{r} {m}({}){r}",
                info.path.display(),
                info.summary(),
                gr = theme.green(),
                w = theme.white(),
                m = theme.muted()
            );
            break path;
        } else {
            let selected = &candidates[chosen - 1];
            println!(
                "  {gr}✓{r} Seleccionado: {w}{}{r} {m}({}){r}",
                selected.path.display(),
                selected.summary(),
                gr = theme.green(),
                w = theme.white(),
                m = theme.muted()
            );
            break selected.path.clone();
        }
    };

    // Step 2: Protocol Mode
    println!();
    theme.print_section_top(&format!("PASO 2/{total_steps} · PROTOCOLO DEL SERVIDOR"));
    println!(
        "  {bd}│{r}   {cy}{b}[1]{r} {w}Dual: UDPFS Ultra-Rápido + SMBv1{r}  {gr}{b}[Recomendado]{r}",
        bd = theme.border(),
        cy = theme.ps2_cyan(),
        w = theme.white(),
        gr = theme.green()
    );
    println!(
        "  {bd}│{r}   {cy}{b}[2]{r} {w}Solo UDPFS Ultra-Rápido{r} {m}(UDP 62966 · sin IP en OPL){r}",
        bd = theme.border(),
        cy = theme.ps2_cyan(),
        w = theme.white(),
        m = theme.muted()
    );
    println!(
        "  {bd}│{r}   {cy}{b}[3]{r} {w}Solo SMBv1 Clásico{r}      {m}(TCP 1024 · cualquier OPL){r}",
        bd = theme.border(),
        cy = theme.ps2_cyan(),
        w = theme.white(),
        m = theme.muted()
    );
    theme.print_section_bottom();

    let mode = loop {
        let input = read_line(&format!(
            "  {cy}❯{r} Protocolo {m}[1]{r}: ",
            cy = theme.ps2_cyan(),
            m = theme.muted()
        ))?;
        match input.as_str() {
            "" | "1" => break CliMode::Dual,
            "2" => break CliMode::UdpfsOnly,
            "3" => break CliMode::SmbOnly,
            _ => println!("  {rd}✗ Elegí 1, 2 o 3.{r}", rd = theme.red()),
        }
    };

    // Step 3: Write access (CFG & VMC)
    println!();
    let allow_write = loop {
        let input = read_line(&format!(
            "  {cy}❯{r} {w}Paso 3/{total_steps}:{r} ¿Permitir escritura para guardar CFG y VMC? {m}[S/n]{r}: ",
            cy = theme.ps2_cyan(),
            w = theme.white(),
            m = theme.muted()
        ))?;
        match input.to_lowercase().as_str() {
            "" | "s" | "si" | "sí" | "y" | "yes" => break true,
            "n" | "no" => break false,
            _ => println!("  {rd}✗ Respondé S (sí) o N (no).{r}", rd = theme.red()),
        }
    };

    // Step 4 (Linux only): Automatic Ethernet direct-cable setup + optional temporary Wi-Fi pause
    let mut wifi_disabled_temporarily = false;
    if has_linux_net_step {
        if let Some(ref eth_dev) = linux_net.ethernet_dev {
            println!();
            theme.print_section_top("PASO 4/4 · CONEXIÓN ETHERNET AUTOMÁTICA (LINUX)");
            let status_txt = if linux_net.ethernet_has_192_168_0_2 {
                format!("{gr}192.168.0.2/24 ACTIVA{r}", gr = theme.green())
            } else {
                format!(
                    "{yl}estado: {}{r} {m}(sin IP fija 192.168.0.2){r}",
                    linux_net.ethernet_state,
                    yl = theme.yellow(),
                    m = theme.muted()
                )
            };
            println!(
                "  {bd}│{r}  {m}Placa detectada:{r} {w}{eth_dev}{r} · {status_txt}",
                bd = theme.border(),
                m = theme.muted(),
                w = theme.white()
            );
            println!("  {bd}│{r}", bd = theme.border());

            let (default_net_opt, opt1_rec, opt2_rec) = if linux_net.ethernet_has_192_168_0_2 {
                ("2", "", format!(" {gr}{b}[Ya lista]{r}", gr = theme.green()))
            } else {
                (
                    "1",
                    " [Recomendado cable directo]",
                    String::new(),
                )
            };

            let opt1_action = if linux_net.ps2_profile_exists {
                "Activar perfil Ethernet 'PS2-OPL' (192.168.0.2/24)"
            } else {
                "Configurar cable directo automático ('PS2-OPL' → 192.168.0.2/24)"
            };

            println!(
                "  {bd}│{r}   {cy}{b}[1]{r} {w}{opt1_action}{r}{gr}{b}{opt1_rec}{r}",
                bd = theme.border(),
                cy = theme.ps2_cyan(),
                w = theme.white(),
                gr = theme.green()
            );
            println!(
                "  {bd}│{r}   {cy}{b}[2]{r} {w}No tocar la red{r} {m}(uso router o ya está lista){r}{opt2_rec}",
                bd = theme.border(),
                cy = theme.ps2_cyan(),
                w = theme.white(),
                m = theme.muted()
            );
            theme.print_section_bottom();

            let use_direct_eth = loop {
                let input = read_line(&format!(
                    "  {cy}❯{r} Red Ethernet {m}[{default_net_opt}]{r}: ",
                    cy = theme.ps2_cyan(),
                    m = theme.muted()
                ))?;
                let pick = if input.is_empty() {
                    default_net_opt
                } else {
                    input.as_str()
                };
                match pick {
                    "1" => break true,
                    "2" => break false,
                    _ => println!("  {rd}✗ Elegí 1 o 2.{r}", rd = theme.red()),
                }
            };

            if use_direct_eth {
                match setup_ps2_ethernet_profile(eth_dev, linux_net.ps2_profile_exists) {
                    Ok(true) => {
                        println!(
                            "  {gr}✓{r} Perfil {w}'PS2-OPL'{r} activo en {cy}{eth_dev}{r} ({w}192.168.0.2/24{r}).",
                            gr = theme.green(),
                            w = theme.white(),
                            cy = theme.ps2_cyan()
                        );
                    }
                    Ok(false) => {
                        println!(
                            "  {gr}✓{r} Perfil {w}'PS2-OPL' (192.168.0.2/24){r} guardado con autoconexión.",
                            gr = theme.green(),
                            w = theme.white()
                        );
                        println!(
                            "  {m}  (En cuanto abras OPL en tu PS2 y encienda el enlace, Linux asignará 192.168.0.2 solo.){r}",
                            m = theme.muted()
                        );
                    }
                    Err(e) => {
                        println!(
                            "  {yl}! No se pudo aplicar el perfil automáticamente ({e}).{r}",
                            yl = theme.yellow()
                        );
                    }
                }
            }

            // If using direct Ethernet (192.168.0.2) AND Wi-Fi is on the same 192.168.0.x subnet,
            // offer to temporarily disable Wi-Fi (auto-restored cleanly on Ctrl+C!).
            if (use_direct_eth || linux_net.ethernet_has_192_168_0_2)
                && linux_net.wifi_in_same_subnet.is_some()
            {
                if let Some((ref wifi_if, ref wifi_ip)) = linux_net.wifi_in_same_subnet {
                    println!();
                    println!(
                        "  {yl}! Tu Wi-Fi ({wifi_if}: {wifi_ip}) está en la misma subred 192.168.0.x que el cable directo.{r}",
                        yl = theme.yellow()
                    );
                    println!(
                        "  {m}  En Linux esto puede impedir que OPL reciba la respuesta del servidor.{r}",
                        m = theme.muted()
                    );
                    let disable_wifi = loop {
                        let input = read_line(&format!(
                            "  {cy}❯{r} ¿Apagar Wi-Fi temporalmente mientras jugás? {m}(se reactiva solo al cerrar con Ctrl+C) [S/n]{r}: ",
                            cy = theme.ps2_cyan(),
                            m = theme.muted()
                        ))?;
                        match input.to_lowercase().as_str() {
                            "" | "s" | "si" | "sí" | "y" | "yes" => break true,
                            "n" | "no" => break false,
                            _ => println!("  {rd}✗ Respondé S (sí) o N (no).{r}", rd = theme.red()),
                        }
                    };

                    if disable_wifi {
                        match set_linux_wifi_enabled(false) {
                            Ok(()) => {
                                wifi_disabled_temporarily = true;
                                println!(
                                    "  {gr}✓{r} Wi-Fi pausado temporalmente {m}(se reactivará automáticamente al presionar Ctrl+C).{r}",
                                    gr = theme.green(),
                                    m = theme.muted()
                                );
                            }
                            Err(e) => {
                                println!(
                                    "  {yl}! No se pudo pausar el Wi-Fi automáticamente ({e}).{r}",
                                    yl = theme.yellow()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // Step 4 (Windows): Optional 1-click Direct Ethernet PC <-> PS2 setup (192.168.0.2 + Firewall UAC)
    if has_win_net_step {
        if let Some(ref eth_name) = win_net.ethernet_name {
            println!();
            theme.print_section_top("PASO 4/4 · CONEXIÓN ETHERNET DIRECTA (WINDOWS · OPCIONAL)");
            let fully_ready = win_net.has_192_168_0_2 && win_net.direct_fw_ready;
            let status_txt = if fully_ready {
                format!(
                    "{gr}192.168.0.2/24 + Firewall cable directo LISTOS{r}",
                    gr = theme.green()
                )
            } else if win_net.has_192_168_0_2 {
                format!(
                    "{yl}192.168.0.2/24 lista · sin regla de Firewall para Red Pública{r}",
                    yl = theme.yellow()
                )
            } else {
                format!("{yl}{}{r}", win_net.ethernet_status, yl = theme.yellow())
            };
            println!(
                "  {bd}│{r}  {m}Placa Ethernet:{r} {w}{eth_name}{r} · {status_txt}",
                bd = theme.border(),
                m = theme.muted(),
                w = theme.white()
            );
            if win_net.net_category.as_deref() == Some("Public") {
                println!(
                    "  {bd}│{r}  {yl}Aviso:{r} {m}Windows clasificó este cable como Red Pública (Red no identificada).{r}",
                    bd = theme.border(),
                    yl = theme.yellow(),
                    m = theme.muted()
                );
            }
            println!("  {bd}│{r}", bd = theme.border());

            let (default_win_opt, opt1_rec, opt2_rec) = if fully_ready {
                ("2", "", format!(" {gr}{b}[Ya lista]{r}", gr = theme.green()))
            } else {
                ("2", "", String::new())
            };
            println!(
                "  {bd}│{r}   {cy}{b}[1]{r} {w}Preparar cable directo PC ↔ PS2 (192.168.0.2/24 + Firewall · UAC){r}{gr}{b}{opt1_rec}{r}",
                bd = theme.border(),
                cy = theme.ps2_cyan(),
                w = theme.white(),
                gr = theme.green()
            );
            println!(
                "  {bd}│{r}   {cy}{b}[2]{r} {w}No tocar la red{r} {m}(uso router o mi Ethernet ya funciona){r}{opt2_rec}",
                bd = theme.border(),
                cy = theme.ps2_cyan(),
                w = theme.white(),
                m = theme.muted()
            );
            theme.print_section_bottom();

            let configure_win_eth = loop {
                let input = read_line(&format!(
                    "  {cy}❯{r} Red Ethernet {m}[{default_win_opt}]{r}: ",
                    cy = theme.ps2_cyan(),
                    m = theme.muted()
                ))?;
                let pick = if input.is_empty() {
                    default_win_opt
                } else {
                    input.as_str()
                };
                match pick {
                    "1" => break true,
                    "2" => break false,
                    _ => println!("  {rd}✗ Elegí 1 o 2.{r}", rd = theme.red()),
                }
            };

            if configure_win_eth {
                match setup_windows_direct_ethernet(eth_name, 1024, 62966) {
                    Ok(()) => {
                        println!(
                            "  {gr}✓{r} Solicitud UAC enviada para {cy}{eth_name}{r} ({w}192.168.0.2/24 + Firewall cable directo{r}).",
                            gr = theme.green(),
                            cy = theme.ps2_cyan(),
                            w = theme.white()
                        );
                        std::thread::sleep(std::time::Duration::from_millis(2200));
                    }
                    Err(e) => {
                        println!(
                            "  {yl}! No se pudo aplicar la configuración ({e}).{r}",
                            yl = theme.yellow()
                        );
                    }
                }
            }
        }
    }

    println!();
    Ok(WizardChoice {
        root,
        mode,
        allow_write,
        wifi_disabled_temporarily,
    })
}
