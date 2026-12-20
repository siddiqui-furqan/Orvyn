//! Modular engine manifests, discovery, capability registry, health checks,
//! and custom external-tool path management.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ENGINE_PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    Builtin,
    SidecarIpc,
    ExternalCli,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EngineHealth {
    Healthy,
    Missing,
    Outdated,
    Corrupt,
    Disabled,
}

impl EngineHealth {
    pub fn label(self) -> &'static str {
        match self {
            EngineHealth::Healthy => "Healthy",
            EngineHealth::Missing => "Missing",
            EngineHealth::Outdated => "Outdated",
            EngineHealth::Corrupt => "Corrupt",
            EngineHealth::Disabled => "Disabled",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Capability {
    pub id: String,
    pub label: String,
    pub category: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    #[serde(default)]
    pub supports_progress: bool,
    #[serde(default)]
    pub supports_pause: bool,
    #[serde(default = "default_true")]
    pub supports_cancel: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default = "default_protocol")]
    pub protocol_version: u32,
    pub kind: EngineKind,
    #[serde(default)]
    pub executable: Option<String>,
    pub license: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub min_orvyn_version: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
}

fn default_protocol() -> u32 {
    ENGINE_PROTOCOL_VERSION
}

impl EngineManifest {
    pub fn parse_toml(raw: &str) -> Result<Self, String> {
        let m: Self = toml::from_str(raw).map_err(|e| format!("Invalid engine.toml: {e}"))?;
        if m.id.trim().is_empty()
            || !m
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!("Invalid engine id '{}'", m.id));
        }
        if m.protocol_version > ENGINE_PROTOCOL_VERSION {
            return Err(format!(
                "Engine '{}' requires protocol v{}, supported max is v{}",
                m.id, m.protocol_version, ENGINE_PROTOCOL_VERSION
            ));
        }
        Ok(m)
    }
}

#[derive(Clone, Debug)]
pub struct RegisteredEngine {
    pub manifest: EngineManifest,
    pub enabled: bool,
    pub health: EngineHealth,
    pub resolved_path: Option<PathBuf>,
    pub disk_bytes: u64,
    pub status_note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct EnginesConfig {
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub custom_paths: BTreeMap<String, String>,
}

pub struct CapabilityRegistry {
    pub engines: Vec<RegisteredEngine>,
    pub config: EnginesConfig,
    pub config_path: PathBuf,
}

impl CapabilityRegistry {
    pub fn discover(managed_dir: &Path, config_path: &Path) -> Self {
        let config: EnginesConfig = fs::read_to_string(config_path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();

        let mut engines = Vec::new();

        // 1. Built-in zero-bloat Tier 1 native engines
        for manifest in builtin_manifests() {
            let enabled = !config.disabled.contains(&manifest.id);
            engines.push(RegisteredEngine {
                health: if enabled {
                    EngineHealth::Healthy
                } else {
                    EngineHealth::Disabled
                },
                resolved_path: None,
                disk_bytes: 0,
                status_note: "Built into Orvyn (offline, MIT)".into(),
                manifest,
                enabled,
            });
        }

        // 2. Managed engine packs under <data_dir>/file_tools/engines/*/engine.toml
        if let Ok(entries) = fs::read_dir(managed_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let mf = p.join("engine.toml");
                if !mf.is_file() {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&mf) {
                    if let Ok(manifest) = EngineManifest::parse_toml(&raw) {
                        let enabled = !config.disabled.contains(&manifest.id);
                        let exe_path = manifest
                            .executable
                            .as_ref()
                            .map(|e| p.join(e))
                            .filter(|ep| ep.is_file());
                        let disk_bytes = exe_path
                            .as_ref()
                            .and_then(|ep| fs::metadata(ep).ok())
                            .map(|md| md.len())
                            .unwrap_or(0);
                        let (health, note) = if !enabled {
                            (EngineHealth::Disabled, "Disabled by user".into())
                        } else if exe_path.is_some() {
                            (EngineHealth::Healthy, "Installed in managed engines folder".into())
                        } else {
                            (EngineHealth::Missing, "Executable not found in engine pack".into())
                        };
                        engines.push(RegisteredEngine {
                            manifest,
                            enabled,
                            health,
                            resolved_path: exe_path,
                            disk_bytes,
                            status_note: note,
                        });
                    }
                }
            }
        }

        // 3. Well-known optional external bridges (FFmpeg & 7-Zip) if not already registered
        for (manifest, candidates) in optional_external_bridges() {
            if engines.iter().any(|e| e.manifest.id == manifest.id) {
                continue;
            }
            let enabled = !config.disabled.contains(&manifest.id);
            let custom = config
                .custom_paths
                .get(&manifest.id)
                .map(PathBuf::from)
                .filter(|p| p.is_file());
            let bundled = manifest
                .executable
                .as_ref()
                .map(|exe| managed_dir.join(&manifest.id).join(exe))
                .filter(|p| p.is_file());
            let is_bundled = bundled.is_some();
            let found = custom.or(bundled).or_else(|| find_executable(&candidates));
            let disk_bytes = found
                .as_ref()
                .and_then(|p| fs::metadata(p).ok())
                .map(|m| m.len())
                .unwrap_or(0);
            let (health, note) = if !enabled {
                (EngineHealth::Disabled, "Disabled by user".into())
            } else if let Some(ref p) = found {
                // Do not mark FFmpeg Ready solely because a file named ffmpeg.exe exists.
                if manifest.id == "media-ffmpeg" {
                    match verify_ffmpeg_executable(p) {
                        Ok(ver_line) => {
                            let kind = if is_bundled { "Bundled" } else { "System" };
                            (EngineHealth::Healthy, format!("{kind} verified ({ver_line}): {}", p.display()))
                        }
                        Err(err) => (
                            EngineHealth::Corrupt,
                            format!("Found {}, but verification failed: {err}", p.display()),
                        ),
                    }
                } else if is_bundled {
                    (EngineHealth::Healthy, format!("Bundled (offline): {}", p.display()))
                } else {
                    (EngineHealth::Healthy, format!("Detected (system): {}", p.display()))
                }
            } else {
                let note = if manifest.id == "media-ffmpeg" {
                    "Enables audio/video conversion, trimming, and supported media operations. Optional (not bundled; GPL-3.0).".into()
                } else {
                    "Optional external tool not installed. Install separately or place in engines folder.".into()
                };
                (EngineHealth::Missing, note)
            };
            engines.push(RegisteredEngine {
                manifest,
                enabled,
                health,
                resolved_path: found,
                disk_bytes,
                status_note: note,
            });
        }

        Self {
            engines,
            config,
            config_path: config_path.to_path_buf(),
        }
    }

    pub fn save_config(&self) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let raw = toml::to_string_pretty(&self.config).map_err(|e| e.to_string())?;
        fs::write(&self.config_path, raw).map_err(|e| e.to_string())
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        if enabled {
            self.config.disabled.retain(|x| x != id);
        } else if !self.config.disabled.iter().any(|x| x == id) {
            self.config.disabled.push(id.to_string());
        }
        if let Some(e) = self.engines.iter_mut().find(|e| e.manifest.id == id) {
            e.enabled = enabled;
            e.health = if !enabled {
                EngineHealth::Disabled
            } else if e.manifest.kind == EngineKind::Builtin || e.resolved_path.is_some() {
                EngineHealth::Healthy
            } else {
                EngineHealth::Missing
            };
        }
        self.save_config()
    }

    /// Returns all healthy, enabled engines supporting `input_ext` (lowercase without dot).
    pub fn compatible_outputs(&self, input_ext: &str) -> Vec<(String, String, String)> {
        let ext = input_ext.trim_start_matches('.').to_ascii_lowercase();
        let mut out = Vec::new();
        for eng in &self.engines {
            if !eng.enabled || eng.health != EngineHealth::Healthy {
                continue;
            }
            for cap in &eng.manifest.capabilities {
                if cap.inputs.iter().any(|i| i.eq_ignore_ascii_case(&ext)) {
                    for o in &cap.outputs {
                        if !o.eq_ignore_ascii_case(&ext) {
                            let pair = (o.clone(), cap.id.clone(), eng.manifest.id.clone());
                            if !out.iter().any(|(x, _, _)| x == o) {
                                out.push(pair);
                            }
                        }
                    }
                }
            }
        }
        out
    }

    pub fn all_capabilities(&self) -> Vec<(&RegisteredEngine, &Capability)> {
        let mut out = Vec::new();
        for e in &self.engines {
            for c in &e.manifest.capabilities {
                out.push((e, c));
            }
        }
        out
    }
}

fn find_executable(candidates: &[String]) -> Option<PathBuf> {
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
        // Also check Windows Package Manager (winget) Links folder for newly installed tools
        #[cfg(windows)]
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            let link = PathBuf::from(&local_app_data)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join(c);
            if link.is_file() {
                return Some(link);
            }
        }
        // Check PATH via `where` without showing a console window
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            if let Ok(out) = Command::new("where")
                .arg(c)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                        let fp = PathBuf::from(first.trim());
                        if fp.is_file() {
                            return Some(fp);
                        }
                    }
                }
            }
        }
    }
    None
}

fn builtin_manifests() -> Vec<EngineManifest> {
    vec![
        EngineManifest {
            id: "core-image".into(),
            name: "Core Image Engine".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT / Apache-2.0 (image crate)".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "image.convert".into(),
                label: "Convert, Resize, Crop, Rotate, Flip, Strip EXIF".into(),
                category: "Image".into(),
                inputs: vec!["png".into(), "jpg".into(), "jpeg".into(), "webp".into(), "bmp".into(), "gif".into(), "tiff".into(), "tif".into(), "ico".into()],
                outputs: vec!["png".into(), "jpg".into(), "webp".into(), "bmp".into(), "gif".into(), "tiff".into(), "ico".into()],
                supports_progress: true,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
        EngineManifest {
            id: "archive-zip".into(),
            name: "ZIP Archive Engine".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT (zip crate)".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "archive.zip".into(),
                label: "Create, Extract & Inspect ZIP".into(),
                category: "Archives".into(),
                inputs: vec!["zip".into()],
                outputs: vec!["zip".into()],
                supports_progress: true,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
        EngineManifest {
            id: "docs-pdf".into(),
            name: "PDF Engine".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT (lopdf crate)".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "pdf.ops".into(),
                label: "Merge, Split, Rotate, Inspect & Image→PDF".into(),
                category: "PDF".into(),
                inputs: vec!["pdf".into(), "png".into(), "jpg".into(), "jpeg".into()],
                outputs: vec!["pdf".into()],
                supports_progress: true,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
        EngineManifest {
            id: "data-structured".into(),
            name: "Structured Data Engine".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "data.convert".into(),
                label: "JSON / TOML / CSV".into(),
                category: "Data".into(),
                inputs: vec!["json".into(), "toml".into(), "csv".into()],
                outputs: vec!["json".into(), "toml".into(), "csv".into()],
                supports_progress: true,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
        EngineManifest {
            id: "media-subs".into(),
            name: "Subtitle Engine".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "subs.convert".into(),
                label: "SRT / VTT / TXT".into(),
                category: "Subtitles".into(),
                inputs: vec!["srt".into(), "vtt".into()],
                outputs: vec!["srt".into(), "vtt".into(), "txt".into()],
                supports_progress: true,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
        EngineManifest {
            id: "privacy-inspect".into(),
            name: "File Inspector & Hash".into(),
            version: "1.0.0".into(),
            protocol_version: 1,
            kind: EngineKind::Builtin,
            executable: None,
            license: "MIT".into(),
            source_url: None,
            sha256: None,
            min_orvyn_version: Some("1.0.0".into()),
            capabilities: vec![Capability {
                id: "file.inspect".into(),
                label: "File Info & Hash".into(),
                category: "Privacy".into(),
                inputs: vec!["*".into()],
                outputs: vec!["json".into(), "txt".into()],
                supports_progress: false,
                supports_pause: false,
                supports_cancel: true,
            }],
        },
    ]
}

fn optional_external_bridges() -> Vec<(EngineManifest, Vec<String>)> {
    vec![
        (
            EngineManifest {
                id: "media-ffmpeg".into(),
                name: "FFmpeg Media Engine".into(),
                version: "external".into(),
                protocol_version: 1,
                kind: EngineKind::ExternalCli,
                executable: Some("ffmpeg.exe".into()),
                license: "LGPL-2.1 / GPL (separate binary)".into(),
                source_url: Some("https://ffmpeg.org/download.html".into()),
                sha256: None,
                min_orvyn_version: None,
                capabilities: vec![
                    Capability {
                        id: "audio.convert".into(),
                        label: "Audio Convert & Trim".into(),
                        category: "Audio".into(),
                        inputs: vec!["mp3".into(), "m4a".into(), "wav".into(), "flac".into(), "ogg".into(), "opus".into()],
                        outputs: vec!["mp3".into(), "m4a".into(), "wav".into(), "flac".into(), "ogg".into(), "opus".into()],
                        supports_progress: true,
                        supports_pause: false,
                        supports_cancel: true,
                    },
                    Capability {
                        id: "video.convert".into(),
                        label: "Video Convert, Trim & Extract Audio".into(),
                        category: "Video".into(),
                        inputs: vec!["mp4".into(), "mov".into(), "mkv".into(), "webm".into(), "avi".into()],
                        outputs: vec!["mp4".into(), "mov".into(), "mkv".into(), "webm".into(), "gif".into(), "mp3".into(), "wav".into()],
                        supports_progress: true,
                        supports_pause: false,
                        supports_cancel: true,
                    },
                ],
            },
            vec!["ffmpeg.exe".into()],
        ),
        (
            EngineManifest {
                id: "archive-7z".into(),
                name: "7-Zip Archive Engine".into(),
                version: "external".into(),
                protocol_version: 1,
                kind: EngineKind::ExternalCli,
                executable: Some("7z.exe".into()),
                license: "LGPL + unRAR (separate binary)".into(),
                source_url: Some("https://www.7-zip.org/".into()),
                sha256: None,
                min_orvyn_version: None,
                capabilities: vec![Capability {
                    id: "archive.ops".into(),
                    label: "Create & Extract Archives".into(),
                    category: "Archives".into(),
                    inputs: vec!["zip".into(), "7z".into(), "rar".into(), "tar".into(), "gz".into()],
                    outputs: vec!["zip".into(), "7z".into(), "tar".into()],
                    supports_progress: false,
                    supports_pause: false,
                    supports_cancel: true,
                }],
            },
            vec![
                "7z.exe".into(),
                "C:\\Program Files\\7-Zip\\7z.exe".into(),
                "C:\\Program Files (x86)\\7-Zip\\7z.exe".into(),
            ],
        ),
    ]
}

/// Official verified winget package ID for FFmpeg (64-bit static build by Gyan).
pub const FFMPEG_WINGET_ID: &str = "Gyan.FFmpeg";
/// Official FFmpeg download page for manual installation when winget is unavailable.
pub const FFMPEG_DOWNLOAD_URL: &str = "https://ffmpeg.org/download.html";

/// Runs `ffmpeg -version` and returns a concise version string only if the binary executes cleanly.
pub fn verify_ffmpeg_executable(path: &Path) -> Result<String, String> {
    let mut cmd = Command::new(path);
    cmd.arg("-version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to launch: {e}"))?;
    if !out.status.success() {
        return Err(format!("exited with status {}", out.status));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let first = stdout.lines().next().unwrap_or("").trim();
    if !first.to_ascii_lowercase().contains("ffmpeg version") {
        return Err("unexpected output from -version".into());
    }
    // Trim trailing copyright noise to keep the card clean
    let short = first
        .split(" Copyright")
        .next()
        .unwrap_or(first)
        .trim()
        .to_string();
    Ok(short)
}

/// Checks whether Windows Package Manager (`winget`) is available on PATH.
pub fn is_winget_available() -> bool {
    let mut cmd = Command::new("winget");
    cmd.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Installs FFmpeg using the verified official `winget` package (`Gyan.FFmpeg`).
/// Does not silently elevate privileges or download arbitrary binaries.
pub fn install_ffmpeg_via_winget() -> Result<String, String> {
    let mut cmd = Command::new("winget");
    cmd.args([
        "install",
        "--id",
        FFMPEG_WINGET_ID,
        "--exact",
        "--source",
        "winget",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Could not start winget: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() {
            "FFmpeg installed via winget.".into()
        } else {
            stdout
        })
    } else {
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        Err(if detail.is_empty() {
            format!("winget exited with status {}", out.status)
        } else {
            detail
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses_and_rejects_bad_protocol_or_id() {
        let ok = r#"
id = "core-image"
name = "Core Image"
version = "1.0.0"
protocol_version = 1
kind = "sidecar_ipc"
license = "MIT"
"#;
        let m = EngineManifest::parse_toml(ok).unwrap();
        assert_eq!(m.id, "core-image");
        assert_eq!(m.kind, EngineKind::SidecarIpc);

        let bad_id = ok.replace("core-image", "../bad");
        assert!(EngineManifest::parse_toml(&bad_id).is_err());

        let future_proto = ok.replace("protocol_version = 1", "protocol_version = 99");
        assert!(EngineManifest::parse_toml(&future_proto).is_err());
    }
}
