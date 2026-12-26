use std::io::{self, Write};
use std::path::PathBuf;

use crate::discovery::{discover_candidates, inspect_candidate, sanitize_user_path, StorageOrigin};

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
}

fn read_line(prompt: &str) -> io::Result<String> {
    print!("{}", prompt);
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

pub fn run_wizard() -> io::Result<WizardChoice> {
    println!();
    println!("============================================================");
    println!("  PS2 OPL Server CLI v2.0 — Asistente Plug & Play");
    println!("  by Vlaeminck · UDPFS Ultra-Rápido + SMBv1 nativo en Rust");
    println!("============================================================");
    println!();

    // Step 1: Auto-detect mounted USB drives & local PS2SMB folders
    let candidates = discover_candidates();

    println!("1) Elegí dónde están (o querés guardar) tus juegos de PS2:");
    println!();

    for (idx, c) in candidates.iter().enumerate() {
        let star = if idx == 0 && (c.total_games() > 0 || c.has_opl_layout) {
            "  [Recomendado]"
        } else {
            ""
        };
        println!(
            "   [{}] {}  ({}){}",
            idx + 1,
            c.path.display(),
            c.summary(),
            star
        );
    }

    let manual_idx = candidates.len() + 1;
    println!("   [{}] Escribir o arrastrar otra ruta manualmente...", manual_idx);
    println!();

    let default_idx = if candidates.is_empty() { manual_idx } else { 1 };
    let root = loop {
        let input = read_line(&format!("   Opción [{}]: ", default_idx))?;
        let chosen = if input.is_empty() {
            default_idx
        } else {
            match input.parse::<usize>() {
                Ok(n) if n >= 1 && n <= manual_idx => n,
                _ => {
                    // Allow user to paste/drag a path directly at the option prompt!
                    let maybe_path = sanitize_user_path(&input);
                    if !maybe_path.as_os_str().is_empty()
                        && (maybe_path.is_dir()
                            || input.contains('/')
                            || input.contains('\\'))
                    {
                        break maybe_path;
                    }
                    println!("   Opción inválida. Elegí un número entre 1 y {}.", manual_idx);
                    continue;
                }
            }
        };

        if chosen == manual_idx {
            println!();
            println!("   Tip: podés arrastrar la carpeta del pendrive o disco directo aquí.");
            let raw = read_line("   Ruta de la carpeta de juegos: ")?;
            let path = sanitize_user_path(&raw);
            if path.as_os_str().is_empty() {
                println!("   La ruta no puede quedar vacía.");
                continue;
            }
            let info = inspect_candidate(path.clone(), StorageOrigin::Local);
            println!("   -> Seleccionado: {} ({})", info.path.display(), info.summary());
            break path;
        } else {
            let selected = &candidates[chosen - 1];
            println!(
                "   -> Seleccionado: {} ({})",
                selected.path.display(),
                selected.summary()
            );
            break selected.path.clone();
        }
    };

    // Step 2: Protocol Mode
    println!();
    println!("2) Elegí el protocolo del servidor:");
    println!("   [1] Dual: UDPFS Ultra-Rápido + SMBv1  [Recomendado]");
    println!("   [2] Solo UDPFS Ultra-Rápido (UDP 62966 · sin configurar IP en OPL)");
    println!("   [3] Solo SMBv1 Clásico (TCP 1024 · compatible con cualquier OPL)");
    println!();

    let mode = loop {
        let input = read_line("   Protocolo [1]: ")?;
        match input.as_str() {
            "" | "1" => break CliMode::Dual,
            "2" => break CliMode::UdpfsOnly,
            "3" => break CliMode::SmbOnly,
            _ => println!("   Elegí 1, 2 o 3."),
        }
    };

    // Step 3: Write access (CFG & VMC)
    println!();
    let allow_write = loop {
        let input = read_line(
            "3) ¿Permitir escritura para guardar configuraciones CFG y VMC? [S/n]: ",
        )?;
        match input.to_lowercase().as_str() {
            "" | "s" | "si" | "sí" | "y" | "yes" => break true,
            "n" | "no" => break false,
            _ => println!("   Respondé S (sí) o N (no)."),
        }
    };

    println!();
    Ok(WizardChoice {
        root,
        mode,
        allow_write,
    })
}
