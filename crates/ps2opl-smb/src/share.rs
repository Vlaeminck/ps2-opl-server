use std::path::{Component, Path, PathBuf};

/// A sandboxed SMB share rooted at an existing local directory.
#[derive(Debug, Clone)]
pub struct Share {
    pub name: String,
    pub root: PathBuf,
}

const RESERVED_WIN_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

impl Share {
    pub fn new(name: impl Into<String>, root: impl AsRef<Path>) -> std::io::Result<Self> {
        let canon = dunce::canonicalize(root.as_ref())?;
        Ok(Self {
            name: name.into(),
            root: canon,
        })
    }

    /// Resolve a share-relative SMB path (`\DVD\Game.iso` or `/DVD/Game.iso`)
    /// safely inside `self.root`.
    ///
    /// Blocks:
    /// - NUL bytes
    /// - `..` traversal components
    /// - Drive letters and Windows Alternate Data Streams (`:`)
    /// - Windows reserved device names (`CON`, `NUL`, `COM1`, ...)
    /// - Symlinks / directory junctions escaping `self.root`
    pub fn resolve(&self, smb_path: &str) -> Option<PathBuf> {
        if smb_path.contains('\0') || smb_path.contains(':') {
            return None;
        }

        let mut clean_parts: Vec<&str> = Vec::new();
        for seg in smb_path.split(['\\', '/']) {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                return None;
            }
            if is_reserved_windows_name(seg) {
                return None;
            }
            // Reject trailing spaces/dots on Windows filenames (classic bypass)
            if seg.ends_with('.') || seg.ends_with(' ') {
                return None;
            }
            clean_parts.push(seg);
        }

        let mut candidate = self.root.clone();
        for part in &clean_parts {
            candidate.push(part);
        }

        if candidate.exists() {
            let real = dunce::canonicalize(&candidate).ok()?;
            if path_is_inside(&real, &self.root) {
                return Some(real);
            }
            return None;
        }

        // Target does not exist yet (e.g., FILE_CREATE / CREATE_DIRECTORY):
        // canonicalize the deepest existing ancestor to ensure no intermediate
        // symlink/junction escapes the share root.
        let mut existing = self.root.clone();
        let mut split_idx = 0usize;
        for (i, part) in clean_parts.iter().enumerate() {
            let next = existing.join(part);
            if next.exists() {
                existing = next;
                split_idx = i + 1;
            } else {
                break;
            }
        }

        let real_ancestor = dunce::canonicalize(&existing).ok()?;
        if !path_is_inside(&real_ancestor, &self.root) {
            return None;
        }

        let mut result = real_ancestor;
        for part in &clean_parts[split_idx..] {
            result.push(part);
        }
        Some(result)
    }

    pub fn is_root(&self, path: &Path) -> bool {
        paths_equal_ci(path, &self.root)
    }

    /// Relative display path for logs (e.g. `DVD/Juego1.iso`).
    pub fn display_relative(&self, local: &Path) -> String {
        if let Ok(rel) = local.strip_prefix(&self.root) {
            let s = rel.to_string_lossy().replace('\\', "/");
            if s.is_empty() {
                "/".to_string()
            } else {
                s
            }
        } else {
            local
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/".to_string())
        }
    }
}

fn is_reserved_windows_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let upper = stem.to_ascii_uppercase();
    RESERVED_WIN_NAMES.contains(&upper.as_str())
}

/// Component-wise containment check (case-insensitive on Windows) so a sibling
/// folder like `C:\PS2SMB-private` can never match root `C:\PS2SMB`.
pub fn path_is_inside(candidate: &Path, root: &Path) -> bool {
    let mut cand_iter = candidate.components();
    for root_comp in root.components() {
        let Some(cand_comp) = cand_iter.next() else {
            return false;
        };
        if !component_eq(cand_comp, root_comp) {
            return false;
        }
    }
    true
}

pub fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let mut ia = a.components();
    let mut ib = b.components();
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return true,
            (Some(ca), Some(cb)) => {
                if !component_eq(ca, cb) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn component_eq(a: Component<'_>, b: Component<'_>) -> bool {
    if cfg!(windows) {
        a.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    } else {
        a == b
    }
}
