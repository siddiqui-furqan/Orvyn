use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub name: String,
    pub path: PathBuf,
}

/// On-demand Start Menu shortcut discovery. Never called during idle or wheel activation.
pub fn discover_installed_apps() -> Vec<DiscoveredApp> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(progdata) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(progdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let mut by_name: BTreeMap<String, PathBuf> = BTreeMap::new();
    for root in roots {
        scan_dir(&root, 0, &mut by_name);
    }

    by_name
        .into_iter()
        .map(|(name, path)| DiscoveredApp { name, path })
        .collect()
}

fn scan_dir(dir: &Path, depth: usize, out: &mut BTreeMap<String, PathBuf>) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir(&path, depth + 1, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("lnk") | Some("exe")) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = stem.to_ascii_lowercase();
        if is_noise_shortcut(&lower) {
            continue;
        }
        out.entry(stem.to_string()).or_insert(path);
    }
}

fn is_noise_shortcut(lower_name: &str) -> bool {
    lower_name.contains("uninstall")
        || lower_name.contains("readme")
        || lower_name.contains("release notes")
        || lower_name.contains("documentation")
        || lower_name.starts_with("help ")
        || lower_name == "help"
        || lower_name.contains("website")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_noise_shortcuts() {
        assert!(is_noise_shortcut("uninstall app"));
        assert!(is_noise_shortcut("readme"));
        assert!(!is_noise_shortcut("visual studio code"));
        assert!(!is_noise_shortcut("discord"));
    }
}
