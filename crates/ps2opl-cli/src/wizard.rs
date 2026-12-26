use std::io::{self, Write};
use std::path::PathBuf;

use crate::discovery::{discover_candidates, inspect_candidate, sanitize_user_path, StorageOrigin};
use crate::ui::Theme;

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

pub fn run_wizard(theme: &Theme) -> io::Result<WizardChoice> {
    let r = theme.reset();
    let b = theme.bold();

    // Step 1: Auto-detect mounted USB drives & local PS2SMB folders
    let candidates = discover_candidates();

    theme.print_section_top("PASO 1/3 · BIBLIOTECA DE JUEGOS Y DISCOS USB");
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
                    // Allow user to paste/drag a path directly at the option prompt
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
    theme.print_section_top("PASO 2/3 · PROTOCOLO DEL SERVIDOR");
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
            "  {cy}❯{r} {w}Paso 3/3:{r} ¿Permitir escritura para guardar CFG y VMC? {m}[S/n]{r}: ",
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

    println!();
    Ok(WizardChoice {
        root,
        mode,
        allow_write,
    })
}
