use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Classification of validated URL / URI destinations for `Action::Url` and `CenterAction::Url`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionUrlKind {
    /// Standard web URL (`http://` or `https://`).
    Web,
    /// Supported Windows system or desktop application URI scheme (e.g. `ms-settings:bluetooth`).
    SystemOrAppUri,
}

const SUPPORTED_URI_SCHEMES: &[&str] = &[
    // Windows system URI schemes
    "ms-settings:",
    "ms-windows-store:",
    "ms-screenclip:",
    "ms-availablenetworks:",
    "ms-actioncenter:",
    "ms-clock:",
    "ms-photos:",
    "ms-paint:",
    "ms-people:",
    "ms-projection:",
    "ms-quick-assist:",
    "ms-get-help:",
    "windowsdefender:",
    "calculator:",
    "bingweather:",
    "msnweather:",
    "mailto:",
    "tel:",
    // Common desktop application URI schemes
    "vscode:",
    "vscode-insiders:",
    "obsidian:",
    "notion:",
    "slack:",
    "discord:",
    "spotify:",
    "steam:",
    "msteams:",
    "zoommtg:",
    "tg:",
    "figma:",
    "linear:",
];

/// Validate a URL or Windows/app URI destination without blindly accepting dangerous schemes.
pub fn validate_action_url(raw: &str) -> Result<ActionUrlKind, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c == '"') {
        return Err("URL contains invalid control or quote characters".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let rest = if lower.starts_with("https://") {
            &trimmed[8..]
        } else {
            &trimmed[7..]
        };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err("Web URL must include a valid host name (e.g. https://example.com)".into());
        }
        return Ok(ActionUrlKind::Web);
    }
    if let Some(scheme) = SUPPORTED_URI_SCHEMES.iter().find(|s| lower.starts_with(*s)) {
        let after = &trimmed[scheme.len()..];
        if after.contains("..") {
            return Err("URI destination cannot contain '..' path traversal".into());
        }
        if *scheme != "mailto:" && trimmed.contains(char::is_whitespace) {
            return Err(format!("URI '{trimmed}' cannot contain unescaped spaces"));
        }
        return Ok(ActionUrlKind::SystemOrAppUri);
    }
    Err(
        "Unsupported URL or URI scheme. Use http://, https://, or a supported Windows/app URI such as ms-settings:bluetooth"
            .into(),
    )
}
pub const DEFAULT_TOML: &str = r##"# RadialWheel settings
# Save this file, then use the tray icon -> "Reload settings".

[general]
# Which mouse button opens the wheel: "xbutton1" (Back), "xbutton2" (Forward), "middle"
trigger = "xbutton1"
# Hold the button this long (milliseconds) to open the wheel. A shorter press is a normal click.
hold_ms = 180
# Or just flick the mouse this many pixels while holding to open it instantly.
flick_px = 26
# "dark" or "light"
theme = "dark"
# Wheel diameter in pixels (at 100% display scaling)
size = 380
# Highlight colour
accent = "#0A84FF"

# Each [[slice]] is one slice of the wheel, clockwise from the top. Use 2 to 12 slices.
# Give each slice ONE action:
#   keys = "ctrl+c"                 press a shortcut
#   run  = "notepad.exe"            open a program (put the path in quotes if it has spaces)
#   url  = "https://claude.ai"      open a website
#
# Key names: letters, digits, f1-f24, enter, esc, tab, space, backspace, delete, insert,
# home, end, pageup, pagedown, up, down, left, right, printscreen,
# media_play_pause, media_next, media_prev, volume_up, volume_down, volume_mute
# Modifiers: ctrl, alt, shift, win

[[slice]]
label = "Copy"
keys = "ctrl+c"

[[slice]]
label = "Paste"
keys = "ctrl+v"

[[slice]]
label = "Undo"
keys = "ctrl+z"

[[slice]]
label = "Redo"
keys = "ctrl+y"

[[slice]]
label = "Snip"
keys = "win+shift+s"

[[slice]]
label = "Desktop"
keys = "win+d"

[[slice]]
label = "Task Mgr"
keys = "ctrl+shift+esc"

[[slice]]
label = "Play / Pause"
keys = "media_play_pause"
"##;

// Runtime view retained for the current Win32 and action code. Versioned persistence is
// decoded into ConfigV1 first, then projected here without changing those call sites.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct General {
    pub trigger: String,
    pub hold_ms: u64,
    pub flick_px: f32,
    pub theme: String,
    pub size: f32,
    pub accent: String,
}

impl Default for General {
    fn default() -> Self {
        Self {
            trigger: "xbutton1".into(),
            hold_ms: 180,
            flick_px: 26.0,
            theme: "dark".into(),
            size: 380.0,
            accent: "#0A84FF".into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Slice {
    pub label: String,
    pub keys: Option<String>,
    pub run: Option<String>,
    pub url: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Config {
    pub general: General,
    pub slice: Vec<Slice>,
}

#[allow(dead_code)]
impl Config {
    pub fn builtin() -> Self {
        let legacy: LegacyConfig =
            toml::from_str(DEFAULT_TOML).expect("built-in legacy TOML is valid");
        let (v1, _) = migrate_legacy(legacy);
        v1.into_runtime()
    }

    pub fn accent_rgb(&self) -> [u8; 3] {
        let s = self.general.accent.trim().trim_start_matches('#');
        if s.len() == 6 {
            if let Ok(v) = u32::from_str_radix(s, 16) {
                return [(v >> 16) as u8, (v >> 8) as u8, v as u8];
            }
        }
        [10, 132, 255]
    }

    pub fn dark(&self) -> bool {
        !self.general.theme.eq_ignore_ascii_case("light")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ConfigV1 {
    pub schema_version: u32,
    pub settings: SettingsV1,
    pub trigger: Trigger,
    pub active_workspace: String,
    pub workspaces: Vec<Workspace>,
}

impl Default for ConfigV1 {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            settings: SettingsV1::default(),
            trigger: Trigger::Middle,
            active_workspace: "general".into(),
            workspaces: vec![Workspace {
                id: "general".into(),
                name: "General".into(),
                icon: Some("home".into()),
                slices: Vec::new(),
                hotkey: None,
                theme: None,
                accent: None,
                size: None,
            }],
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WheelAnimStyle {
    #[default]
    Bloom,
    Sweep,
    Cascade,
    Pop,
    Orbit,
    Fade,
    None,
}

impl WheelAnimStyle {
    pub const ALL: &'static [WheelAnimStyle] = &[
        WheelAnimStyle::Bloom,
        WheelAnimStyle::Sweep,
        WheelAnimStyle::Cascade,
        WheelAnimStyle::Pop,
        WheelAnimStyle::Orbit,
        WheelAnimStyle::Fade,
        WheelAnimStyle::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WheelAnimStyle::Bloom => "Bloom",
            WheelAnimStyle::Sweep => "Sweep",
            WheelAnimStyle::Cascade => "Cascade",
            WheelAnimStyle::Pop => "Pop",
            WheelAnimStyle::Orbit => "Orbit",
            WheelAnimStyle::Fade => "Fade",
            WheelAnimStyle::None => "None",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            WheelAnimStyle::Bloom => "Radial expansion",
            WheelAnimStyle::Sweep => "Orbital swing-in",
            WheelAnimStyle::Cascade => "Sequential reveal",
            WheelAnimStyle::Pop => "Gentle scale-in",
            WheelAnimStyle::Orbit => "Glide along ring",
            WheelAnimStyle::Fade => "Minimal fade-in",
            WheelAnimStyle::None => "Instant open",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnimSpeed {
    Snappy,
    #[default]
    Normal,
    Relaxed,
}

impl AnimSpeed {
    pub const ALL: &'static [AnimSpeed] = &[
        AnimSpeed::Snappy,
        AnimSpeed::Normal,
        AnimSpeed::Relaxed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AnimSpeed::Snappy => "Snappy",
            AnimSpeed::Normal => "Normal",
            AnimSpeed::Relaxed => "Relaxed",
        }
    }

    pub fn factor(self) -> f32 {
        match self {
            AnimSpeed::Snappy => 0.6,
            AnimSpeed::Normal => 1.0,
            AnimSpeed::Relaxed => 1.55,
        }
    }
}

/// Queries Windows Personalization setting (`AppsUseLightTheme`).
/// Returns `true` when Windows apps are configured to use Light mode.
pub fn windows_apps_use_light_theme() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        );
        status.is_ok() && value != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Queries Windows accessibility setting (`SPI_GETCLIENTAREAANIMATION`).
/// Returns `false` when the user disabled "Animation effects" in Windows Settings.
pub fn windows_allows_animations() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };
        let mut enabled: i32 = 1;
        let ok = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            enabled != 0
        } else {
            true
        }
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SettingsV1 {
    pub hold_ms: u64,
    pub flick_px: f32,
    pub theme: String,
    pub size: f32,
    pub accent: String,
    pub selection_mode: SelectionMode,
    pub fullscreen_policy: FullscreenPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_hotkey: Option<String>,
    pub opacity: f32,
    pub blur_radius: f32,
    pub inner_ratio: f32,
    pub icon_size: f32,
    pub tile_spacing: f32,
    pub font_size: f32,
    pub font_family: String,
    pub anim_open_ms: u64,
    pub anim_close_ms: u64,
    pub wheel_animation: WheelAnimStyle,
    pub anim_speed: AnimSpeed,
    pub hub_spin: HubSpin,
    pub hover_glow: bool,
    pub show_icons: bool,
    pub show_labels: bool,
    pub always_show_labels: bool,
    pub reduced_motion: bool,
    pub allow_injected: bool,
    pub center_action: CenterAction,
    pub workspace_switch_mode: WorkspaceSwitchMode,
    pub onboarding_completed: bool,
    pub show_dashboard_on_launch: bool,
}
impl Default for SettingsV1 {
    fn default() -> Self {
        Self {
            hold_ms: 180,
            flick_px: 26.0,
            theme: "dark".into(),
            size: 360.0,
            accent: "#2563EB".into(),
            selection_mode: SelectionMode::Direction,
            fullscreen_policy: FullscreenPolicy::Allow,
            wheel_hotkey: None,
            opacity: 0.90,
            blur_radius: 9.0,
            inner_ratio: 0.40,
            icon_size: 56.0,
            tile_spacing: 14.0,
            font_size: 13.0,
            font_family: "seguisb.ttf".into(),
            anim_open_ms: 200,
            anim_close_ms: 130,
            wheel_animation: WheelAnimStyle::Bloom,
            anim_speed: AnimSpeed::Normal,
            hub_spin: HubSpin::Once,
            hover_glow: true,
            show_icons: true,
            show_labels: true,
            always_show_labels: false,
            reduced_motion: false,
            allow_injected: false,
            center_action: CenterAction::Cancel,
            workspace_switch_mode: WorkspaceSwitchMode::Hotkeys,
            onboarding_completed: false,
            show_dashboard_on_launch: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum HubSpin {
    Off,
    #[default]
    Once,
    Always,
}

impl HubSpin {
    pub const ALL: &'static [HubSpin] = &[HubSpin::Off, HubSpin::Once, HubSpin::Always];
    pub fn label(self) -> &'static str {
        match self {
            HubSpin::Off => "Still",
            HubSpin::Once => "Once",
            HubSpin::Always => "Spin",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    XButton1,
    XButton2,
    Middle,
    ShiftRight,
}
impl Default for Trigger {
    fn default() -> Self {
        Self::Middle
    }
}
impl Trigger {
    fn as_legacy(&self) -> &'static str {
        match self {
            Self::XButton1 => "xbutton1",
            Self::XButton2 => "xbutton2",
            Self::Middle => "middle",
            Self::ShiftRight => "shift_right",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    Direction,
    Pointer,
}
impl Default for SelectionMode {
    fn default() -> Self {
        Self::Direction
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FullscreenPolicy {
    Allow,
    SuppressFullscreen,
    SuppressGames,
}
impl Default for FullscreenPolicy {
    fn default() -> Self {
        Self::Allow
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSwitchMode {
    #[default]
    Hotkeys,
    Picker,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IconMode {
    #[default]
    Auto,
    Native,
    Vector,
    Custom,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CenterAction {
    None,
    #[default]
    Cancel,
    WorkspacePicker,
    Shortcut {
        chord: String,
    },
    Launch {
        executable: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        working_directory: Option<PathBuf>,
    },
    OpenTarget {
        target: PathBuf,
    },
    Url {
        url: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub slices: Vec<WheelSlice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WheelSlice {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconRef>,
    #[serde(default)]
    pub icon_mode: IconMode,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WheelSlice>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IconRef {
    Builtin { name: String },
    File { path: PathBuf },
    Favicon { url: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Shortcut {
        chord: String,
    },
    Launch {
        executable: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        working_directory: Option<PathBuf>,
    },
    OpenTarget {
        target: PathBuf,
    },
    Url {
        url: String,
    },
    Command {
        executable: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        working_directory: Option<PathBuf>,
    },
    SwitchWorkspace {
        workspace_id: String,
    },
    Folder,
    WorkspacePicker,
    // Retains legacy `run` text byte-for-byte when executable/argument boundaries are uncertain.
    LegacyCommand {
        raw: String,
    },
    // Retains unsupported/malformed legacy slice data in migrated TOML for repair; never executable.
    UnsupportedLegacy {
        raw: toml::Value,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    pub message: String,
}

impl ConfigV1 {
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            out.push(diag(
                "schema_version",
                format!(
                    "expected {}, found {}",
                    CURRENT_SCHEMA_VERSION, self.schema_version
                ),
            ));
        }
        if !(60..=1500).contains(&self.settings.hold_ms) {
            out.push(diag("settings.hold_ms", "must be 60..=1500"));
        }
        if !self.settings.flick_px.is_finite() || !(8.0..=200.0).contains(&self.settings.flick_px) {
            out.push(diag("settings.flick_px", "must be finite and 8..=200"));
        }
        if !self.settings.size.is_finite() || !(240.0..=640.0).contains(&self.settings.size) {
            out.push(diag("settings.size", "must be finite and 240..=640"));
        }
        if !valid_theme(&self.settings.theme) {
            out.push(diag(
                "settings.theme",
                "must be dark, light, midnight, crimson, emerald, or amber",
            ));
        }
        if !valid_color(&self.settings.accent) {
            out.push(diag("settings.accent", "must be a six-digit RGB hex color"));
        }
        if !self.settings.opacity.is_finite() || !(0.10..=0.90).contains(&self.settings.opacity) {
            out.push(diag("settings.opacity", "must be finite and 0.10..=0.90"));
        }
        if !self.settings.blur_radius.is_finite()
            || !(0.0..=24.0).contains(&self.settings.blur_radius)
        {
            out.push(diag(
                "settings.blur_radius",
                "must be finite and 0.0..=24.0",
            ));
        }
        if !self.settings.inner_ratio.is_finite()
            || !(0.25..=0.60).contains(&self.settings.inner_ratio)
        {
            out.push(diag(
                "settings.inner_ratio",
                "must be finite and 0.25..=0.60",
            ));
        }
        if !self.settings.icon_size.is_finite() || !(24.0..=96.0).contains(&self.settings.icon_size)
        {
            out.push(diag("settings.icon_size", "must be finite and 24.0..=96.0"));
        }
        if !self.settings.tile_spacing.is_finite()
            || !(0.0..=48.0).contains(&self.settings.tile_spacing)
        {
            out.push(diag(
                "settings.tile_spacing",
                "must be finite and 0.0..=48.0",
            ));
        }
        if !self.settings.font_size.is_finite() || !(10.0..=24.0).contains(&self.settings.font_size)
        {
            out.push(diag("settings.font_size", "must be finite and 10.0..=24.0"));
        }
        if self.settings.anim_open_ms > 600 {
            out.push(diag("settings.anim_open_ms", "must be 0..=600"));
        }
        if self.settings.anim_close_ms > 600 {
            out.push(diag("settings.anim_close_ms", "must be 0..=600"));
        }
        if let Some(hk) = &self.settings.wheel_hotkey {
            if !hk.trim().is_empty() && !valid_chord(hk) {
                out.push(diag("settings.wheel_hotkey", "invalid hotkey chord"));
            }
        }
        match &self.settings.center_action {
            CenterAction::Shortcut { chord } if !valid_chord(chord) => {
                out.push(diag(
                    "settings.center_action.chord",
                    "invalid shortcut chord",
                ));
            }
            CenterAction::Url { url } => {
                if let Err(msg) = validate_action_url(url) {
                    out.push(diag("settings.center_action.url", msg));
                }
            }
            CenterAction::Launch { executable, .. } if executable.as_os_str().is_empty() => {
                out.push(diag(
                    "settings.center_action.executable",
                    "must not be empty",
                ));
            }
            CenterAction::OpenTarget { target } if target.as_os_str().is_empty() => {
                out.push(diag("settings.center_action.target", "must not be empty"));
            }
            _ => {}
        }
        if self.workspaces.is_empty() {
            out.push(diag("workspaces", "at least one workspace is required"));
        }
        let mut ids = BTreeSet::new();
        let mut slice_ids = BTreeSet::new();
        for (wi, workspace) in self.workspaces.iter().enumerate() {
            if workspace.id.trim().is_empty() {
                out.push(diag(format!("workspaces[{wi}].id"), "must not be empty"));
            }
            if !ids.insert(workspace.id.clone()) {
                out.push(diag(
                    format!("workspaces[{wi}].id"),
                    "duplicate workspace ID",
                ));
            }
            if workspace.name.trim().is_empty() {
                out.push(diag(format!("workspaces[{wi}].name"), "must not be empty"));
            }
            if let Some(hk) = &workspace.hotkey {
                if !hk.trim().is_empty() && !valid_chord(hk) {
                    out.push(diag(
                        format!("workspaces[{wi}].hotkey"),
                        "invalid hotkey chord",
                    ));
                }
            }
            if let Some(th) = &workspace.theme {
                if !valid_theme(th) {
                    out.push(diag(
                        format!("workspaces[{wi}].theme"),
                        "must be dark or light",
                    ));
                }
            }
            if let Some(ac) = &workspace.accent {
                if !valid_color(ac) {
                    out.push(diag(
                        format!("workspaces[{wi}].accent"),
                        "must be a six-digit RGB hex color",
                    ));
                }
            }
            if let Some(sz) = workspace.size {
                if !sz.is_finite() || !(240.0..=640.0).contains(&sz) {
                    out.push(diag(
                        format!("workspaces[{wi}].size"),
                        "must be finite and 240..=640",
                    ));
                }
            }
            if !(1..=12).contains(&workspace.slices.len()) {
                out.push(diag(
                    format!("workspaces[{wi}].slices"),
                    "must contain 1..=12 slices",
                ));
            }
            for (si, slice) in workspace.slices.iter().enumerate() {
                let p = format!("workspaces[{wi}].slices[{si}]");
                validate_slice_tree(slice, &p, 0, &self.workspaces, &mut slice_ids, &mut out);
            }
        }
        if !self
            .workspaces
            .iter()
            .any(|w| w.id == self.active_workspace)
        {
            out.push(diag("active_workspace", "does not match a workspace ID"));
        }
        out
    }

    fn into_runtime(&self) -> Config {
        let active = self
            .workspaces
            .iter()
            .find(|w| w.id == self.active_workspace)
            .or_else(|| self.workspaces.first());
        let slices: Vec<Slice> = active
            .map(|w| {
                w.slices
                    .iter()
                    .map(|s| {
                        let mut item = Slice {
                            label: s.label.clone(),
                            ..Slice::default()
                        };
                        match &s.action {
                            Action::Shortcut { chord } => item.keys = Some(chord.clone()),
                            Action::Launch {
                                executable, args, ..
                            }
                            | Action::Command {
                                executable, args, ..
                            } => {
                                let raw = if args.is_empty() {
                                    executable.to_string_lossy().into_owned()
                                } else {
                                    format!("\"{}\" {}", executable.display(), args.join(" "))
                                };
                                item.run = Some(raw);
                            }
                            Action::LegacyCommand { raw } => item.run = Some(raw.clone()),
                            Action::OpenTarget { target } => {
                                item.run = Some(target.to_string_lossy().into_owned())
                            }
                            Action::Url { url } => item.url = Some(url.clone()),
                            Action::SwitchWorkspace { .. }
                            | Action::Folder
                            | Action::WorkspacePicker
                            | Action::UnsupportedLegacy { .. } => {}
                        }
                        item
                    })
                    .collect()
            })
            .unwrap_or_default();
        Config {
            general: General {
                trigger: self.trigger.as_legacy().into(),
                hold_ms: self.settings.hold_ms,
                flick_px: self.settings.flick_px,
                theme: self.settings.theme.clone(),
                size: self.settings.size,
                accent: self.settings.accent.clone(),
            },
            slice: if slices.len() >= 2 {
                slices
            } else {
                Config::builtin().slice
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct LegacyGeneral {
    trigger: String,
    hold_ms: u64,
    flick_px: f32,
    theme: String,
    size: f32,
    accent: String,
}
impl Default for LegacyGeneral {
    fn default() -> Self {
        let d = General::default();
        Self {
            trigger: d.trigger,
            hold_ms: d.hold_ms,
            flick_px: d.flick_px,
            theme: d.theme,
            size: d.size,
            accent: d.accent,
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct LegacySlice {
    label: String,
    keys: Option<String>,
    run: Option<String>,
    url: Option<String>,
}
impl Default for LegacySlice {
    fn default() -> Self {
        Self {
            label: String::new(),
            keys: None,
            run: None,
            url: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Default)]
#[serde(default)]
struct LegacyConfig {
    general: LegacyGeneral,
    slice: Vec<toml::Value>,
}

fn validate_slice_tree(
    slice: &WheelSlice,
    path: &str,
    depth: usize,
    workspaces: &[Workspace],
    slice_ids: &mut BTreeSet<String>,
    out: &mut Vec<Diagnostic>,
) {
    if depth > 5 {
        out.push(diag(path.to_string(), "folder nesting depth exceeds 5"));
        return;
    }
    if slice.id.trim().is_empty() {
        out.push(diag(format!("{path}.id"), "must not be empty"));
    }
    if !slice_ids.insert(slice.id.clone()) {
        out.push(diag(format!("{path}.id"), "duplicate slice ID"));
    }
    if slice.label.trim().is_empty() || slice.label.chars().count() > 64 {
        out.push(diag(
            format!("{path}.label"),
            "must contain 1..=64 characters",
        ));
    }
    match &slice.action {
        Action::Shortcut { chord } if !valid_chord(chord) => out.push(diag(
            format!("{path}.action.chord"),
            "invalid shortcut chord",
        )),
        Action::Url { url } => {
            if let Err(msg) = validate_action_url(url) {
                out.push(diag(format!("{path}.action.url"), msg));
            }
        }
        Action::SwitchWorkspace { workspace_id }
            if !workspaces.iter().any(|w| w.id == *workspace_id) =>
        {
            out.push(diag(
                format!("{path}.action.workspace_id"),
                "does not match a workspace ID",
            ))
        }
        Action::Folder => {
            if slice.children.is_empty() || slice.children.len() > 12 {
                out.push(diag(
                    format!("{path}.children"),
                    "folder must contain 1..=12 child slices",
                ));
            }
            for (ci, child) in slice.children.iter().enumerate() {
                let cp = format!("{path}.children[{ci}]");
                validate_slice_tree(child, &cp, depth + 1, workspaces, slice_ids, out);
            }
        }
        _ => {}
    }
}

impl WheelSlice {
    pub fn new(id: impl Into<String>, label: impl Into<String>, action: Action) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            icon: None,
            icon_mode: IconMode::Auto,
            action,
            children: Vec::new(),
        }
    }
}

fn migrate_legacy(legacy: LegacyConfig) -> (ConfigV1, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let trigger = match legacy.general.trigger.to_ascii_lowercase().as_str() {
        "xbutton1" | "back" => Trigger::XButton1,
        "xbutton2" | "forward" => Trigger::XButton2,
        "middle" => Trigger::Middle,
        "shift_right" => Trigger::ShiftRight,
        other => {
            diagnostics.push(diag(
                "general.trigger",
                format!("unsupported trigger '{other}', using xbutton1"),
            ));
            Trigger::XButton1
        }
    };
    let mut slices = Vec::new();
    for (index, raw) in legacy.slice.into_iter().enumerate() {
        let path = format!("slice[{index}]");
        let parsed: Result<LegacySlice, _> = raw.clone().try_into();
        let candidate = match parsed {
            Ok(s) => s,
            Err(e) => {
                let message = format!("invalid legacy slice: {e}");
                diagnostics.push(diag(&path, message.clone()));
                slices.push(WheelSlice::new(
                    stable_id("slice", index, &raw.to_string()),
                    format!("Invalid item {}", index + 1),
                    Action::UnsupportedLegacy {
                        raw,
                        diagnostic: message,
                    },
                ));
                continue;
            }
        };
        let count = candidate.keys.is_some() as u8
            + candidate.run.is_some() as u8
            + candidate.url.is_some() as u8;
        let label = if candidate.label.trim().is_empty() {
            format!("Item {}", index + 1)
        } else {
            candidate.label.clone()
        };
        let action = if count != 1 {
            let message = if count == 0 {
                "legacy slice has no action"
            } else {
                "legacy slice has multiple actions"
            };
            diagnostics.push(diag(&path, message));
            Action::UnsupportedLegacy {
                raw: raw.clone(),
                diagnostic: message.into(),
            }
        } else if let Some(keys) = candidate.keys {
            Action::Shortcut { chord: keys }
        } else if let Some(url) = candidate.url {
            Action::Url { url }
        } else {
            let raw_command = candidate.run.unwrap_or_default();
            if command_boundary_is_unambiguous(&raw_command) {
                let (executable, args) = split_unambiguous_command(&raw_command);
                Action::Launch {
                    executable: PathBuf::from(executable),
                    args,
                    working_directory: None,
                }
            } else {
                diagnostics.push(diag(format!("{path}.run"), "ambiguous legacy command preserved verbatim; no executable/argument split attempted"));
                Action::LegacyCommand { raw: raw_command }
            }
        };
        slices.push(WheelSlice::new(
            stable_id("slice", index, &format!("{label}\0{}", raw)),
            label,
            action,
        ));
    }
    let had_fewer_than_two = slices.len() < 2;
    if had_fewer_than_two {
        let defaults = Config::builtin().slice;
        for (index, item) in defaults.iter().enumerate() {
            let action = if let Some(keys) = &item.keys {
                Action::Shortcut {
                    chord: keys.clone(),
                }
            } else if let Some(run) = &item.run {
                Action::LegacyCommand { raw: run.clone() }
            } else {
                Action::Url {
                    url: item.url.clone().unwrap_or_default(),
                }
            };
            slices.push(WheelSlice::new(
                stable_id("fallback", index, &item.label),
                item.label.clone(),
                action,
            ));
        }
    }
    if had_fewer_than_two {
        diagnostics.push(diag(
            "slice",
            "fewer than two legacy slices; built-in items appended without deleting legacy entries",
        ));
    }
    let cfg = ConfigV1 {
        schema_version: CURRENT_SCHEMA_VERSION,
        settings: SettingsV1 {
            hold_ms: legacy.general.hold_ms.clamp(60, 1500),
            flick_px: if legacy.general.flick_px.is_finite() {
                legacy.general.flick_px.clamp(8.0, 200.0)
            } else {
                26.0
            },
            theme: if valid_theme(&legacy.general.theme) {
                legacy.general.theme
            } else {
                diagnostics.push(diag(
                    "general.theme",
                    "invalid theme preserved only in diagnostics; using dark",
                ));
                "dark".into()
            },
            size: if legacy.general.size.is_finite() {
                legacy.general.size.clamp(240.0, 640.0)
            } else {
                380.0
            },
            accent: if valid_color(&legacy.general.accent) {
                legacy.general.accent
            } else {
                diagnostics.push(diag("general.accent", "invalid color; using default"));
                "#0A84FF".into()
            },
            ..SettingsV1::default()
        },
        trigger,
        active_workspace: "general".into(),
        workspaces: vec![Workspace {
            id: "general".into(),
            name: "General".into(),
            icon: Some("home".into()),
            slices,
            hotkey: None,
            theme: None,
            accent: None,
            size: None,
        }],
    };
    (cfg, diagnostics)
}

fn command_boundary_is_unambiguous(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    // Only split a fully quoted executable followed by whitespace and arguments, or a bare
    // executable token without whitespace. All other legacy strings remain opaque.
    // Any quoted executable tail has Windows quoting rules; keep it opaque.
    s.strip_prefix('"').is_none() && !s.chars().any(char::is_whitespace)
}
fn split_unambiguous_command(raw: &str) -> (String, Vec<String>) {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(i) = rest.find('"') {
            let exe = rest[..i].to_string();
            let args = rest[i + 1..]
                .trim()
                .split_whitespace()
                .map(str::to_string)
                .collect();
            return (exe, args);
        }
    }
    (s.into(), Vec::new())
}
fn stable_id(kind: &str, index: usize, material: &str) -> String {
    // FNV-1a over normalized UTF-8; deterministic across process runs and Rust versions.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in material.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("migrated-{kind}-{index:02}-{hash:016x}")
}
pub const THEME_PRESETS: &[(&str, &str, &str)] = &[
    ("dark", "Dark Glass", "#0A84FF"),
    ("light", "Frosted Light", "#007AFF"),
    ("system", "Match Windows", "#2563EB"),
    ("midnight", "Midnight Indigo", "#5E5CE6"),
    ("crimson", "Crimson Carbon", "#FF375F"),
    ("emerald", "Emerald Glass", "#30D158"),
    ("amber", "Amber Slate", "#FF9F0A"),
];

fn valid_theme(s: &str) -> bool {
    THEME_PRESETS
        .iter()
        .any(|(id, _, _)| s.eq_ignore_ascii_case(id))
}
pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let x = s.trim().trim_start_matches('#');
    if x.len() == 6 {
        if let Ok(v) = u32::from_str_radix(x, 16) {
            return Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
    }
    None
}

fn valid_color(s: &str) -> bool {
    let x = s.strip_prefix('#').unwrap_or(s);
    x.len() == 6 && x.bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_chord(s: &str) -> bool {
    crate::actions::parse_shortcut(s).is_ok()
}
fn diag(path: impl Into<String>, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        path: path.into(),
        message: message.into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    Installed,
    Portable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageInfo {
    pub kind: StorageKind,
    pub data_dir: PathBuf,
    pub fallback_reason: Option<String>,
}

static STORAGE_INFO: OnceLock<StorageInfo> = OnceLock::new();

pub fn resolve_storage_info(
    exe_dir: Option<&Path>,
    appdata_dir: Option<&Path>,
    force_portable: bool,
) -> StorageInfo {
    let installed_dir = appdata_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Orvyn");

    let portable_detected = force_portable
        || exe_dir
            .map(|d| {
                d.join("portable.flag").exists()
                    || d.join("portable.txt").exists()
                    || d.join(".portable").exists()
                    || d.join("data").is_dir()
            })
            .unwrap_or(false);

    if portable_detected {
        if let Some(dir) = exe_dir {
            let portable_data = dir.join("data");
            match ensure_dir_writable(&portable_data) {
                Ok(()) => {
                    return StorageInfo {
                        kind: StorageKind::Portable,
                        data_dir: portable_data,
                        fallback_reason: None,
                    };
                }
                Err(e) => {
                    return StorageInfo {
                        kind: StorageKind::Portable,
                        data_dir: installed_dir.clone(),
                        fallback_reason: Some(format!(
                            "Portable data directory '{}' is not writable ({e}). Falling back to '{}'.",
                            portable_data.display(),
                            installed_dir.display()
                        )),
                    };
                }
            }
        }
    }

    StorageInfo {
        kind: StorageKind::Installed,
        data_dir: installed_dir,
        fallback_reason: None,
    }
}

fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let probe = dir.join(format!(".orvyn-write-test-{}", std::process::id()));
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
        .map_err(|e| e.to_string())?;
    f.write_all(b"ok").map_err(|e| e.to_string())?;
    drop(f);
    let _ = fs::remove_file(&probe);
    Ok(())
}

pub fn init_storage_mode(force_portable: bool) -> &'static StorageInfo {
    STORAGE_INFO.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        let env_portable = std::env::var_os("ORVYN_PORTABLE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        resolve_storage_info(
            exe_dir.as_deref(),
            appdata.as_deref(),
            force_portable || env_portable,
        )
    })
}

pub fn storage_info() -> &'static StorageInfo {
    init_storage_mode(false)
}

pub fn config_dir() -> PathBuf {
    storage_info().data_dir.clone()
}

pub fn icon_cache_dir() -> PathBuf {
    config_dir().join("icon_cache")
}

pub fn legacy_config_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("RadialWheel")
}
pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// Copy an existing legacy-directory config into the new Orvyn location if the new file does
/// not exist yet. The legacy file is left untouched as a backup.
pub fn migrate_legacy_dir_file(legacy_file: &Path, new_file: &Path) -> Result<bool, String> {
    if new_file.exists() || !legacy_file.exists() {
        return Ok(false);
    }
    let bytes = fs::read(legacy_file)
        .map_err(|e| format!("read legacy config {}: {e}", legacy_file.display()))?;
    write_new_file(new_file, &bytes)
        .map_err(|e| format!("write migrated config {}: {e}", new_file.display()))?;
    Ok(true)
}

#[derive(Debug, PartialEq, Eq)]
enum SchemaKind {
    Legacy,
    V1,
    Current,
    Future(u32),
}
fn detect_schema(value: &toml::Value) -> Result<SchemaKind, String> {
    match value.get("schema_version") {
        None => Ok(SchemaKind::Legacy),
        Some(v) => {
            let version = v
                .as_integer()
                .ok_or_else(|| "schema_version must be an integer".to_string())?;
            if version < 1 {
                Err(format!("unsupported schema_version {version}"))
            } else if version == 1 {
                Ok(SchemaKind::V1)
            } else if version > CURRENT_SCHEMA_VERSION as i64 {
                Ok(SchemaKind::Future(version as u32))
            } else {
                Ok(SchemaKind::Current)
            }
        }
    }
}

impl ConfigV1 {
    pub fn with_presets() -> Self {
        let mut cfg = Self::builtin();
        cfg.trigger = Trigger::Middle;
        cfg.workspaces = Self::default_workspaces();
        cfg
    }

    pub fn default_workspaces() -> Vec<Workspace> {
        let mut general = Self::builtin().workspaces.into_iter().next().unwrap();
        general.icon = Some("home".into());
        let mk_key = |id: &str, label: &str, chord: &str| {
            WheelSlice::new(
                id,
                label,
                Action::Shortcut {
                    chord: chord.into(),
                },
            )
        };
        let mk_cmd = |id: &str, label: &str, exe: &str| {
            WheelSlice::new(
                id,
                label,
                Action::Launch {
                    executable: PathBuf::from(exe),
                    args: Vec::new(),
                    working_directory: None,
                },
            )
        };
        let mk_url = |id: &str, label: &str, url: &str| {
            WheelSlice::new(id, label, Action::Url { url: url.into() })
        };

        // Add a default nested Utilities folder and Workspace Switcher slice to General
        // so first-time users can immediately experience folders and workspace switching.
        if general.slices.len() >= 8 {
            general.slices[6] = WheelSlice {
                id: "gen-folder-utils".into(),
                label: "Utilities".into(),
                description: Some("System & apps".into()),
                icon: Some(IconRef::Builtin {
                    name: "folder".into(),
                }),
                icon_mode: IconMode::Vector,
                action: Action::Folder,
                children: vec![
                    mk_key("gen-u-01", "Task Mgr", "ctrl+shift+esc"),
                    mk_cmd("gen-u-02", "Terminal", "wt.exe"),
                    mk_cmd("gen-u-03", "Explorer", "explorer.exe"),
                    mk_key("gen-u-04", "Lock", "win+l"),
                ],
            };
            general.slices.push(WheelSlice {
                id: "gen-ws-picker".into(),
                label: "Workspaces".into(),
                description: Some("Switch context".into()),
                icon: Some(IconRef::Builtin {
                    name: "workspace".into(),
                }),
                icon_mode: IconMode::Vector,
                action: Action::WorkspacePicker,
                children: Vec::new(),
            });
        }

        let gaming = Workspace {
            id: "gaming".into(),
            name: "Gaming".into(),
            icon: Some("gamepad".into()),
            hotkey: None,
            theme: None,
            accent: Some("#FF3B30".into()),
            size: None,
            slices: vec![
                mk_key("gam-01", "Screenshot", "win+alt+printscreen"),
                mk_key("gam-02", "Game Bar", "win+g"),
                mk_key("gam-03", "Mute Mic", "ctrl+shift+m"),
                mk_key("gam-04", "Vol Up", "volume_up"),
                mk_key("gam-05", "Vol Down", "volume_down"),
                mk_key("gam-06", "Mute", "volume_mute"),
                mk_key("gam-07", "Play / Pause", "media_play_pause"),
                mk_key("gam-08", "Alt+Tab", "alt+tab"),
            ],
        };

        let work = Workspace {
            id: "work".into(),
            name: "Work".into(),
            icon: Some("code".into()),
            hotkey: None,
            theme: None,
            accent: Some("#34C759".into()),
            size: None,
            slices: vec![
                mk_cmd("wrk-01", "Terminal", "wt.exe"),
                mk_cmd("wrk-02", "Explorer", "explorer.exe"),
                mk_url("wrk-03", "Browser", "https://google.com"),
                mk_key("wrk-04", "Snip", "win+shift+s"),
                mk_key("wrk-05", "Copy", "ctrl+c"),
                mk_key("wrk-06", "Paste", "ctrl+v"),
                mk_key("wrk-07", "Task View", "win+tab"),
                mk_key("wrk-08", "Lock", "win+l"),
            ],
        };

        let streaming = Workspace {
            id: "streaming".into(),
            name: "Streaming".into(),
            icon: Some("media".into()),
            hotkey: None,
            theme: None,
            accent: Some("#AF52DE".into()),
            size: None,
            slices: vec![
                mk_key("str-01", "Mute", "volume_mute"),
                mk_key("str-02", "Play / Pause", "media_play_pause"),
                mk_key("str-03", "Next Track", "media_next"),
                mk_key("str-04", "Prev Track", "media_prev"),
                mk_key("str-05", "Record", "ctrl+shift+r"),
                mk_key("str-06", "Snip", "win+shift+s"),
                mk_url("str-07", "Twitch", "https://twitch.tv"),
                mk_key("str-08", "Vol Up", "volume_up"),
            ],
        };

        vec![general, gaming, work, streaming]
    }

    pub fn raw_theme(&self) -> &str {
        self.active_workspace_ref()
            .theme
            .as_deref()
            .unwrap_or(&self.settings.theme)
    }

    pub fn effective_theme(&self) -> &str {
        let raw = self.raw_theme();
        if raw.eq_ignore_ascii_case("system") {
            if windows_apps_use_light_theme() {
                "light"
            } else {
                "dark"
            }
        } else {
            raw
        }
    }

    pub fn effective_accent_rgb(&self) -> [u8; 3] {
        let hex = self
            .active_workspace_ref()
            .accent
            .as_deref()
            .unwrap_or(&self.settings.accent);
        parse_hex_rgb(hex).unwrap_or([10, 132, 255])
    }

    pub fn effective_dark(&self) -> bool {
        !self.effective_theme().eq_ignore_ascii_case("light")
    }

    pub fn effective_anim_style(&self) -> WheelAnimStyle {
        if self.settings.reduced_motion || !windows_allows_animations() {
            WheelAnimStyle::None
        } else {
            self.settings.wheel_animation
        }
    }

    pub fn effective_open_ms(&self) -> u64 {
        if self.effective_anim_style() == WheelAnimStyle::None {
            0
        } else {
            ((self.settings.anim_open_ms as f32) * self.settings.anim_speed.factor())
                .round()
                .max(0.0) as u64
        }
    }

    pub fn effective_close_ms(&self) -> u64 {
        if self.effective_anim_style() == WheelAnimStyle::None {
            0
        } else {
            ((self.settings.anim_close_ms as f32) * self.settings.anim_speed.factor())
                .round()
                .max(0.0) as u64
        }
    }

    pub fn effective_size(&self) -> f32 {
        self.active_workspace_ref()
            .size
            .unwrap_or(self.settings.size)
    }

    pub fn create_workspace(&mut self, name: &str) -> String {
        let base: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let base = base.trim_matches('-');
        let prefix = if base.is_empty() { "workspace" } else { base };
        let mut id = prefix.to_string();
        let mut n = 2usize;
        while self.workspaces.iter().any(|w| w.id == id) {
            id = format!("{prefix}-{n}");
            n += 1;
        }
        let slices = vec![
            WheelSlice::new(
                format!("{id}-slice-1"),
                "Copy",
                Action::Shortcut {
                    chord: "ctrl+c".into(),
                },
            ),
            WheelSlice::new(
                format!("{id}-slice-2"),
                "Paste",
                Action::Shortcut {
                    chord: "ctrl+v".into(),
                },
            ),
        ];
        self.workspaces.push(Workspace {
            id: id.clone(),
            name: name.trim().to_string(),
            icon: Some("workspace".into()),
            slices,
            hotkey: None,
            theme: None,
            accent: None,
            size: None,
        });
        id
    }

    pub fn duplicate_workspace(&mut self, id: &str) -> Option<String> {
        let src = self.workspaces.iter().find(|w| w.id == id)?.clone();
        let new_name = format!("{} Copy", src.name);
        let new_id = self.create_workspace(&new_name);
        if let Some(dst) = self.workspaces.iter_mut().find(|w| w.id == new_id) {
            dst.icon = src.icon;
            dst.theme = src.theme;
            dst.accent = src.accent;
            dst.size = src.size;
            dst.slices = src
                .slices
                .into_iter()
                .enumerate()
                .map(|(i, s)| renumber_slice_tree(s, &format!("{new_id}-slice-{}", i + 1)))
                .collect();
        }
        Some(new_id)
    }

    #[allow(dead_code)]
    pub fn rename_workspace(&mut self, id: &str, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == id) {
            w.name = trimmed.to_string();
            true
        } else {
            false
        }
    }

    pub fn delete_workspace(&mut self, id: &str) -> bool {
        if self.workspaces.len() <= 1 {
            return false;
        }
        let Some(pos) = self.workspaces.iter().position(|w| w.id == id) else {
            return false;
        };
        self.workspaces.remove(pos);
        if self.active_workspace == id {
            self.active_workspace = self.workspaces[0].id.clone();
        }
        true
    }

    pub fn builtin() -> Self {
        let legacy: LegacyConfig =
            toml::from_str(DEFAULT_TOML).expect("built-in legacy TOML is valid");
        let (v1, _) = migrate_legacy(legacy);
        v1
    }

    pub fn active_workspace_ref(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active_workspace)
            .or_else(|| self.workspaces.first())
            .expect("ConfigV1 always has at least one workspace")
    }
}

#[allow(dead_code)]
pub fn load() -> (Config, Option<String>) {
    load_from_path(&config_path())
}

#[allow(dead_code)]
pub fn load_from_path(path: &Path) -> (Config, Option<String>) {
    let (v1, err, _read_only) = load_v1_from_path(path);
    (v1.into_runtime(), err)
}

fn renumber_slice_tree(mut slice: WheelSlice, new_id: &str) -> WheelSlice {
    slice.id = new_id.to_string();
    slice.children = slice
        .children
        .into_iter()
        .enumerate()
        .map(|(i, c)| renumber_slice_tree(c, &format!("{new_id}-{}", i + 1)))
        .collect();
    slice
}

pub fn load_v1() -> (ConfigV1, Option<String>, bool) {
    let info = storage_info();
    let target = config_path();
    if info.kind == StorageKind::Installed && !target.exists() {
        let legacy = legacy_config_dir().join("config.toml");
        if let Err(e) = migrate_legacy_dir_file(&legacy, &target) {
            return (
                ConfigV1::with_presets(),
                Some(format!("could not migrate RadialWheel config: {e}")),
                false,
            );
        }
    }
    load_v1_from_path(&target)
}

pub fn save_v1(cfg: &ConfigV1) -> Result<(), String> {
    persist_versioned(&config_path(), cfg)
}

pub fn load_v1_from_path(path: &Path) -> (ConfigV1, Option<String>, bool) {
    if !path.exists() {
        let presets = ConfigV1::with_presets();
        if let Ok(toml_str) = toml::to_string_pretty(&presets) {
            if let Err(e) = write_new_file(path, toml_str.as_bytes()) {
                return (
                    presets,
                    Some(format!("could not create config: {e}")),
                    false,
                );
            }
        }
    }
    let mut bytes = Vec::new();
    if let Err(e) = fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)) {
        return (
            ConfigV1::builtin(),
            Some(format!("could not read config: {e}")),
            false,
        );
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s,
        Err(e) => {
            return (
                ConfigV1::builtin(),
                Some(format!(
                    "config is not UTF-8: {e}; original file was not changed"
                )),
                false,
            )
        }
    };
    let value: toml::Value = match toml::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            return (
                ConfigV1::builtin(),
                Some(format!(
                    "malformed TOML: {e}; original file was not changed"
                )),
                false,
            )
        }
    };
    match detect_schema(&value) {
        Ok(SchemaKind::Future(version)) => (
            ConfigV1::builtin(),
            Some(format!(
                "config schema {version} is newer than supported schema {CURRENT_SCHEMA_VERSION}; file was not changed"
            )),
            true,
        ),
        Err(e) => (
            ConfigV1::builtin(),
            Some(format!("{e}; file was not changed")),
            false,
        ),
        Ok(SchemaKind::V1) => match value.try_into::<ConfigV1>() {
            Ok(mut cfg) => {
                cfg.schema_version = CURRENT_SCHEMA_VERSION;
                // Existing v1 users upgrading to v2 have already used the app before;
                // keep their silent tray startup while upgrading icon_size if it was a tiny v1 glyph size.
                if cfg.settings.icon_size <= 28.0 {
                    cfg.settings.icon_size = 56.0;
                }
                if cfg.settings.opacity < 0.50 {
                    cfg.settings.opacity = 0.90;
                }
                cfg.settings.onboarding_completed = true;
                let diagnostics = cfg.validate();
                if !diagnostics.is_empty() {
                    return (
                        ConfigV1::builtin(),
                        Some(format_diagnostics(
                            &diagnostics,
                            "v1 configuration migration failed validation; file was not changed",
                        )),
                        false,
                    );
                }
                match persist_versioned(path, &cfg) {
                    Ok(()) => (cfg, None, false),
                    Err(e) => (
                        cfg,
                        Some(format!("v1 migration not saved: {e}")),
                        false,
                    ),
                }
            }
            Err(e) => (
                ConfigV1::builtin(),
                Some(format!(
                    "invalid v1 configuration: {e}; file was not changed"
                )),
                false,
            ),
        },
        Ok(SchemaKind::Current) => match value.try_into::<ConfigV1>() {
            Ok(cfg) => {
                let diagnostics = cfg.validate();
                if diagnostics.is_empty() {
                    (cfg, None, false)
                } else {
                    (
                        ConfigV1::builtin(),
                        Some(format_diagnostics(
                            &diagnostics,
                            "versioned configuration rejected; file was not changed",
                        )),
                        false,
                    )
                }
            }
            Err(e) => (
                ConfigV1::builtin(),
                Some(format!(
                    "invalid versioned configuration: {e}; file was not changed"
                )),
                false,
            ),
        },
        Ok(SchemaKind::Legacy) => {
            let legacy: LegacyConfig = match value.try_into() {
                Ok(v) => v,
                Err(e) => {
                    return (
                        ConfigV1::builtin(),
                        Some(format!(
                            "invalid legacy configuration: {e}; original file was not changed"
                        )),
                        false,
                    )
                }
            };
            let (cfg, diagnostics) = migrate_legacy(legacy);
            let hard = cfg
                .validate()
                .into_iter()
                .filter(|d| !d.message.starts_with("legacy slice has"))
                .collect::<Vec<_>>();
            if !hard.is_empty() {
                return (
                    ConfigV1::builtin(),
                    Some(format_diagnostics(
                        &hard,
                        "legacy migration validation failed; original file was not changed",
                    )),
                    false,
                );
            }
            match persist_versioned(path, &cfg) {
                Ok(()) => {
                    let warning = if diagnostics.is_empty() {
                        None
                    } else {
                        Some(format_diagnostics(
                            &diagnostics,
                            "configuration migrated; review diagnostics",
                        ))
                    };
                    (cfg, warning, false)
                }
                Err(e) => {
                    let fallback = legacy_runtime_fallback_v1(text).unwrap_or_else(ConfigV1::builtin);
                    (
                        fallback,
                        Some(format!(
                            "migration not saved: {e}; original file remains available"
                        )),
                        false,
                    )
                }
            }
        }
    }
}
fn legacy_runtime_fallback_v1(text: &str) -> Option<ConfigV1> {
    let value: toml::Value = toml::from_str(text).ok()?;
    let legacy: LegacyConfig = value.try_into().ok()?;
    let (v1, _) = migrate_legacy(legacy);
    Some(v1)
}
fn format_diagnostics(ds: &[Diagnostic], title: &str) -> String {
    let mut s = title.to_string();
    for d in ds {
        s.push_str(&format!("\n{}: {}", d.path, d.message));
    }
    s
}

fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}
fn persist_versioned(path: &Path, cfg: &ConfigV1) -> Result<(), String> {
    let serialized = toml::to_string_pretty(cfg).map_err(|e| format!("serialize: {e}"))?;
    let verify: ConfigV1 = toml::from_str(&serialized)
        .map_err(|e| format!("serialized config failed to parse: {e}"))?;
    let diagnostics = verify.validate();
    if !diagnostics.is_empty() {
        return Err(format_diagnostics(
            &diagnostics,
            "serialized config failed validation",
        ));
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("create config directory: {e}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let temp = parent.join(format!(".config.{}.{}.tmp", std::process::id(), stamp));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| format!("create temp: {e}"))?;
    if let Err(e) = f
        .write_all(serialized.as_bytes())
        .and_then(|_| f.sync_all())
    {
        let _ = fs::remove_file(&temp);
        return Err(format!("write temp: {e}"));
    }
    drop(f);
    // The backup name is reserved only after the candidate is on disk, so a failed temp write
    // never leaves an empty backup placeholder behind.
    let backup = if path.exists() {
        match reserve_backup_path(path, stamp) {
            Ok(p) => Some(p),
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }
    } else {
        None
    };
    // Copy and sync the original bytes before any replacement. Once created, a backup is
    // never deleted by this function, so it stays recoverable after later failures.
    if let Some(backup) = &backup {
        // `fs::copy` overwrites the reserved empty file in place, so the handle is opened for
        // writing here only to flush it; a read-only handle can't call sync_all on Windows.
        let copied = fs::copy(path, backup).and_then(|_| {
            OpenOptions::new()
                .write(true)
                .open(backup)
                .and_then(|f| f.sync_all())
        });
        if let Err(e) = copied {
            // The reserved file is ours and the original still sits at `path`, so removing
            // the partial copy loses nothing.
            let _ = fs::remove_file(&temp);
            let _ = fs::remove_file(backup);
            return Err(format!("create backup {}: {e}", backup.display()));
        }
    }
    if let Err(e) = replace_file(&temp, path) {
        // ReplaceFileW failed, so `path` still holds the original bytes.
        let _ = fs::remove_file(&temp);
        return Err(format!("replace config: {e}"));
    }
    if let Err(e) = verify_readback(path, cfg) {
        // Any verification failure after replacement rolls back to the exact original bytes.
        let Some(backup) = &backup else {
            let _ = fs::remove_file(path);
            return Err(format!("{e}; no previous configuration existed to restore"));
        };
        if let Err(restore_error) = restore_backup(backup, path) {
            return Err(format!(
                "{e}; automatic restore failed ({restore_error}); original preserved at {}",
                backup.display()
            ));
        }
        return Err(format!(
            "{e}; previous configuration restored from {}",
            backup.display()
        ));
    }
    Ok(())
}
/// Picks a backup path that no earlier backup uses. An existing `config.toml.bak` is never
/// overwritten: the file is reserved with `create_new`, and a timestamped name is used on collision.
fn reserve_backup_path(path: &Path, stamp: u128) -> Result<PathBuf, String> {
    let candidates = std::iter::once(path.with_extension("toml.bak"))
        .chain((0..100u32).map(|n| path.with_extension(format!("toml.{stamp}.{n}.bak"))));
    for candidate in candidates {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("reserve backup {}: {e}", candidate.display())),
        }
    }
    Err("no free backup name available".into())
}

#[cfg(test)]
thread_local! {
    static FORCE_READBACK_FAILURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
fn forced_readback_failure() -> bool {
    FORCE_READBACK_FAILURE.with(|c| c.get())
}
#[cfg(not(test))]
fn forced_readback_failure() -> bool {
    false
}

fn verify_readback(path: &Path, cfg: &ConfigV1) -> Result<(), String> {
    if forced_readback_failure() {
        return Err("forced readback mismatch".into());
    }
    let readback = fs::read_to_string(path).map_err(|e| format!("readback: {e}"))?;
    let actual: ConfigV1 = toml::from_str(&readback).map_err(|e| format!("readback parse: {e}"))?;
    if actual != *cfg {
        return Err("readback differs from migrated config".into());
    }
    Ok(())
}

fn replace_file(temp: &Path, target: &Path) -> std::io::Result<()> {
    // ReplaceFileW requires an existing destination. With no prior file, a rename is the
    // correct atomic install.
    if !target.exists() {
        return fs::rename(temp, target);
    }
    // std::fs::rename is atomic on the same volume on Unix; Windows rename does not replace an
    // existing destination, so use ReplaceFileW there. This config is a Windows application.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
        let t: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        let s: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            ReplaceFileW(
                PCWSTR(t.as_ptr()),
                PCWSTR(s.as_ptr()),
                PCWSTR::null(),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            )
        }
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(temp, target)
    }
}
fn restore_backup(backup: &Path, target: &Path) -> std::io::Result<()> {
    let restore = target.with_extension("toml.restore.tmp");
    fs::copy(backup, &restore)?;
    if target.exists() {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
            let t: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
            let r: Vec<u16> = restore.as_os_str().encode_wide().chain(Some(0)).collect();
            unsafe {
                ReplaceFileW(
                    PCWSTR(t.as_ptr()),
                    PCWSTR(r.as_ptr()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
            }
            .map_err(|e| std::io::Error::other(e.to_string()))?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            fs::rename(restore, target)
        }
    } else {
        fs::rename(restore, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn temp_dir() -> PathBuf {
        let base = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        loop {
            let seq = NEXT.fetch_add(1, Ordering::SeqCst);
            let p = base.join(format!("rw-config-{pid}-{nanos}-{seq}"));
            match fs::create_dir(&p) {
                Ok(()) => return p,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("failed to create unique temp dir {}: {e}", p.display()),
            }
        }
    }
    fn load_text(text: &str) -> (Config, Option<String>, PathBuf) {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        fs::write(&path, text).unwrap();
        let (cfg, err) = load_from_path(&path);
        (cfg, err, path)
    }
    fn default_text() -> String {
        DEFAULT_TOML.to_string()
    }
    #[test]
    fn checked_in_legacy_fixtures_migrate() {
        for fixture in [
            include_str!("../tests/fixtures/legacy-default.toml"),
            include_str!("../tests/fixtures/legacy-custom.toml"),
            include_str!("../tests/fixtures/legacy-missing-optional.toml"),
        ] {
            let (_, error, path) = load_text(fixture);
            assert!(
                error.is_none()
                    || error
                        .as_deref()
                        .unwrap()
                        .contains("built-in items appended"),
                "{error:?}"
            );
            let migrated: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            assert_eq!(migrated.schema_version, CURRENT_SCHEMA_VERSION);
        }
    }

    #[test]
    fn checked_in_ambiguous_fixture_keeps_raw_commands() {
        let fixture = include_str!("../tests/fixtures/legacy-ambiguous-commands.toml");
        let (_, error, path) = load_text(fixture);
        assert!(error.as_deref().unwrap().contains("preserved verbatim"));
        let migrated: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        for index in 0..3 {
            assert!(matches!(
                migrated.workspaces[0].slices[index].action,
                Action::LegacyCommand { .. }
            ));
        }
        assert!(matches!(
            migrated.workspaces[0].slices[3].action,
            Action::Launch { .. }
        ));
    }

    #[test]
    fn checked_in_multiple_action_fixture_is_retained() {
        let fixture = include_str!("../tests/fixtures/legacy-invalid-multiple-actions.toml");
        let (_, error, path) = load_text(fixture);
        assert!(error.as_deref().unwrap().contains("multiple actions"));
        let migrated: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(matches!(
            migrated.workspaces[0].slices[1].action,
            Action::UnsupportedLegacy { .. }
        ));
    }

    #[test]
    fn migrates_config_from_legacy_directory_without_deleting_source() {
        let root = temp_dir();
        let legacy_file = root.join("RadialWheel").join("config.toml");
        let new_file = root.join("Orvyn").join("config.toml");
        fs::create_dir_all(legacy_file.parent().unwrap()).unwrap();
        let sample = "schema_version = 1\ntrigger = \"middle\"\nactive_workspace = \"general\"\n[[workspaces]]\nid = \"general\"\nname = \"General\"\n[[workspaces.slices]]\nid = \"s1\"\nlabel = \"A\"\n[workspaces.slices.action]\ntype = \"shortcut\"\nchord = \"ctrl+c\"\n[[workspaces.slices]]\nid = \"s2\"\nlabel = \"B\"\n[workspaces.slices.action]\ntype = \"shortcut\"\nchord = \"ctrl+v\"\n";
        fs::write(&legacy_file, sample).unwrap();

        let copied = migrate_legacy_dir_file(&legacy_file, &new_file).unwrap();
        assert!(copied);
        assert_eq!(fs::read_to_string(&new_file).unwrap(), sample);
        assert!(legacy_file.exists());
        // Idempotent when destination already exists
        assert!(!migrate_legacy_dir_file(&legacy_file, &new_file).unwrap());
    }

    #[test]
    fn default_config_rejects_injected_events() {
        assert!(!SettingsV1::default().allow_injected);
        assert!(!ConfigV1::with_presets().settings.allow_injected);
    }

    #[test]
    fn default_legacy_migrates_and_preserves_defaults() {
        let (cfg, err, path) = load_text(&default_text());
        assert!(err.is_none(), "{err:?}");
        assert_eq!(cfg.slice.len(), 8);
        assert_eq!(cfg.slice[0].keys.as_deref(), Some("ctrl+c"));
        let saved = fs::read_to_string(path).unwrap();
        assert!(saved.contains("schema_version = 2"));
        assert!(saved.contains("active_workspace = \"general\""));
    }
    #[test]
    fn custom_legacy_and_appearance_are_preserved() {
        let text="[general]\ntrigger='middle'\nhold_ms=400\nflick_px=42.0\ntheme='light'\nsize=500.0\naccent='#ABCDEF'\n[[slice]]\nlabel='One'\nkeys='ctrl+a'\n[[slice]]\nlabel='Two'\nurl='https://example.com'\n";
        let (c, e, _) = load_text(text);
        assert!(e.is_none(), "{e:?}");
        assert_eq!(c.general.trigger, "middle");
        assert_eq!(c.general.hold_ms, 400);
        assert_eq!(c.general.flick_px, 42.0);
        assert_eq!(c.general.theme, "light");
        assert_eq!(c.general.size, 500.0);
        assert_eq!(c.general.accent, "#ABCDEF");
        assert_eq!(c.slice.len(), 2);
    }
    #[test]
    fn all_legacy_action_types_migrate() {
        let text="[[slice]]\nlabel='K'\nkeys='ctrl+c'\n[[slice]]\nlabel='U'\nurl='https://x.test'\n[[slice]]\nlabel='R'\nrun='notepad.exe'\n";
        let (_, e, path) = load_text(text);
        assert!(e.is_none(), "{e:?}");
        let v: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(matches!(
            v.workspaces[0].slices[0].action,
            Action::Shortcut { .. }
        ));
        assert!(matches!(
            v.workspaces[0].slices[1].action,
            Action::Url { .. }
        ));
        assert!(matches!(
            v.workspaces[0].slices[2].action,
            Action::Launch { .. }
        ));
    }
    #[test]
    fn missing_optional_fields_get_defaults() {
        let (c, e, _) =
            load_text("[[slice]]\nlabel='A'\nkeys='a'\n[[slice]]\nlabel='B'\nkeys='b'\n");
        assert!(e.is_none(), "{e:?}");
        assert_eq!(c.general.hold_ms, 180);
    }
    #[test]
    fn invalid_and_multiple_actions_are_retained_not_executed() {
        let text =
            "[[slice]]\nlabel='A'\nkeys='a'\n[[slice]]\nlabel='B'\nkeys='b'\nrun='calc.exe'\n";
        let (_, e, path) = load_text(text);
        assert!(e.as_deref().unwrap().contains("multiple actions"));
        let v: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(matches!(
            v.workspaces[0].slices[1].action,
            Action::UnsupportedLegacy { .. }
        ));
    }
    #[test]
    fn malformed_toml_is_untouched() {
        let text = "[general\nmissing";
        let (_, e, path) = load_text(text);
        assert!(e.is_some());
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
    #[test]
    fn unknown_future_version_is_not_downgraded() {
        let text = "schema_version=77\nfuture='keep'\n";
        let (_, e, path) = load_text(text);
        assert!(e.unwrap().contains("newer"));
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
    #[test]
    fn ambiguous_windows_commands_stay_verbatim() {
        for raw in [
            r#"C:\Program Files\App\app.exe /flag"#,
            r#""C:\Apps\app.exe" /one "two words""#,
            r#""C:\Apps\app.exe""#,
        ] {
            let text = format!(
                "[[slice]]\nlabel='A'\nrun={:?}\n[[slice]]\nlabel='B'\nkeys='b'\n",
                raw
            );
            let (_, _, path) = load_text(&text);
            let v: ConfigV1 = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            assert!(
                matches!(&v.workspaces[0].slices[0].action,Action::LegacyCommand{raw:r} if r==raw)
            );
        }
    }
    #[test]
    fn ambiguous_legacy_command_reports_warning() {
        let text="[[slice]]\nlabel='A'\nrun='C:/Program Files/A.exe /x'\n[[slice]]\nlabel='B'\nkeys='b'\n";
        let (_, e, _) = load_text(text);
        assert!(e.unwrap().contains("preserved verbatim"));
    }
    #[test]
    fn stable_ids_and_migration_idempotency() {
        let (c, e, path) = load_text(&default_text());
        assert!(e.is_none());
        let first = fs::read_to_string(&path).unwrap();
        let (again, e2) = load_from_path(&path);
        assert!(e2.is_none());
        let second = fs::read_to_string(&path).unwrap();
        assert_eq!(first, second);
        assert_eq!(c.slice.len(), again.slice.len());
    }
    #[test]
    fn migration_backup_contains_exact_original_bytes() {
        let text = "[[slice]]\nlabel='A'\nkeys='a'\n[[slice]]\nlabel='B'\nkeys='b'\n";
        let (_, _, path) = load_text(text);
        assert_eq!(
            fs::read_to_string(path.with_extension("toml.bak")).unwrap(),
            text
        );
    }
    #[test]
    fn failed_write_keeps_original() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        let original = "[[slice]]\nlabel='A'\nkeys='a'\n";
        fs::write(&path, original).unwrap();
        // A directory at the backup destination forces a pre-replace failure.
        fs::create_dir(path.with_extension("toml.bak")).unwrap();
        let r = persist_versioned(&path, &ConfigV1::default());
        assert!(r.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
    #[test]
    fn existing_backup_is_never_overwritten() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        let primary = path.with_extension("toml.bak");
        let legacy = "[[slice]]\nlabel='A'\nkeys='a'\n[[slice]]\nlabel='B'\nkeys='b'\n";
        let sentinel = "earlier backup that must survive";
        fs::write(&path, legacy).unwrap();
        fs::write(&primary, sentinel).unwrap();
        let (_, _) = load_from_path(&path);
        assert_eq!(fs::read_to_string(&primary).unwrap(), sentinel);
        let rotated: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                name.starts_with("config.toml.") && name.ends_with(".bak") && *p != primary
            })
            .collect();
        assert_eq!(rotated.len(), 1, "exactly one fallback backup expected");
        assert_eq!(fs::read_to_string(&rotated[0]).unwrap(), legacy);
    }

    fn valid_candidate() -> ConfigV1 {
        let mut c = ConfigV1::default();
        c.workspaces[0].slices = vec![
            WheelSlice::new(
                "one",
                "One",
                Action::Shortcut {
                    chord: "ctrl+a".into(),
                },
            ),
            WheelSlice::new(
                "two",
                "Two",
                Action::Shortcut {
                    chord: "ctrl+b".into(),
                },
            ),
        ];
        c
    }

    #[test]
    fn failed_readback_restores_previous_configuration() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        let original = "[[slice]]\nlabel='A'\nkeys='a'\n[[slice]]\nlabel='B'\nkeys='b'\n";
        fs::write(&path, original).unwrap();
        FORCE_READBACK_FAILURE.with(|c| c.set(true));
        let result = persist_versioned(&path, &valid_candidate());
        FORCE_READBACK_FAILURE.with(|c| c.set(false));
        let err = result.unwrap_err();
        assert!(err.contains("previous configuration restored"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(path.with_extension("toml.bak")).unwrap(),
            original
        );
    }

    #[test]
    fn failed_readback_without_prior_file_removes_candidate() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        FORCE_READBACK_FAILURE.with(|c| c.set(true));
        let result = persist_versioned(&path, &valid_candidate());
        FORCE_READBACK_FAILURE.with(|c| c.set(false));
        let err = result.unwrap_err();
        assert!(err.contains("no previous configuration"), "{err}");
        assert!(!path.exists());
    }

    #[test]
    fn backup_restoration_recovers_original_configuration() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        let backup = path.with_extension("toml.bak");
        let original = "legacy bytes that must survive";
        fs::write(&path, "corrupted replacement").unwrap();
        fs::write(&backup, original).unwrap();
        restore_backup(&backup, &path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn fixture_malformed_and_future_files_remain_unchanged() {
        for text in [
            include_str!("../tests/fixtures/legacy-malformed.toml"),
            include_str!("../tests/fixtures/future-schema.toml"),
        ] {
            let (_, error, path) = load_text(text);
            assert!(error.is_some());
            assert_eq!(fs::read_to_string(path).unwrap(), text);
        }
    }

    #[test]
    fn duplicate_ids_are_diagnosed() {
        let mut c = ConfigV1::default();
        let ws = &mut c.workspaces[0];
        ws.slices = vec![
            WheelSlice::new("same", "A", Action::Shortcut { chord: "a".into() }),
            WheelSlice::new("same", "B", Action::Shortcut { chord: "b".into() }),
        ];
        assert!(c
            .validate()
            .iter()
            .any(|d| d.message.contains("duplicate slice ID")));
        c.workspaces.push(c.workspaces[0].clone());
        assert!(c
            .validate()
            .iter()
            .any(|d| d.message.contains("duplicate workspace ID")));
    }
    #[test]
    fn canonical_schema_round_trips() {
        let c = ConfigV1::default();
        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("schema_version = 2"));
        assert!(text.contains("[settings]"));
        assert!(text.contains("[[workspaces]]"));
        let decoded: ConfigV1 = toml::from_str(&text).unwrap();
        assert_eq!(c, decoded);
    }

    #[test]
    fn v1_config_migrates_to_v2_safely_and_preserves_backup() {
        let dir = temp_dir();
        let path = dir.join("config.toml");
        let v1_toml = r##"
schema_version = 1
trigger = "middle"
active_workspace = "general"

[settings]
hold_ms = 220
flick_px = 30.0
theme = "dark"
size = 400.0
accent = "#0A84FF"
icon_size = 24.0
opacity = 0.38

[[workspaces]]
id = "general"
name = "General"

[[workspaces.slices]]
id = "s1"
label = "Copy"
[workspaces.slices.action]
type = "shortcut"
chord = "ctrl+c"

[[workspaces.slices]]
id = "s2"
label = "Paste"
[workspaces.slices.action]
type = "shortcut"
chord = "ctrl+v"
"##;
        fs::write(&path, v1_toml).unwrap();
        let (cfg, err, read_only) = load_v1_from_path(&path);
        assert!(err.is_none(), "{err:?}");
        assert!(!read_only);
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(cfg.settings.hold_ms, 220);
        assert_eq!(cfg.settings.icon_size, 56.0);
        assert!(cfg.settings.onboarding_completed);
        assert_eq!(
            fs::read_to_string(path.with_extension("toml.bak")).unwrap(),
            v1_toml
        );
    }

    #[test]
    fn nested_folder_config_validates_and_round_trips() {
        let mut cfg = ConfigV1::with_presets();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let decoded: ConfigV1 = toml::from_str(&text).unwrap();
        assert_eq!(cfg, decoded);
        assert!(decoded.validate().is_empty());

        // Empty folder is rejected
        if let Some(folder) = cfg.workspaces[0]
            .slices
            .iter_mut()
            .find(|s| s.action == Action::Folder)
        {
            folder.children.clear();
        }
        let diags = cfg.validate();
        assert!(diags
            .iter()
            .any(|d| d.message.contains("1..=12 child slices")));
    }

    #[test]
    fn center_action_validation_catches_invalid_chord_and_url() {
        let mut cfg = ConfigV1::with_presets();
        cfg.settings.center_action = CenterAction::Url {
            url: "ftp://invalid".into(),
        };
        assert!(cfg
            .validate()
            .iter()
            .any(|d| d.path == "settings.center_action.url"));
        cfg.settings.center_action = CenterAction::Shortcut {
            chord: "ctrl+".into(),
        };
        assert!(cfg
            .validate()
            .iter()
            .any(|d| d.path == "settings.center_action.chord"));
    }

    #[test]
    fn portable_and_installed_storage_resolution() {
        let root = temp_dir();
        let exe_dir = root.join("Orvyn-Portable");
        let appdata = root.join("AppData");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&appdata).unwrap();

        // Without portable markers -> Installed
        let installed = resolve_storage_info(Some(&exe_dir), Some(&appdata), false);
        assert_eq!(installed.kind, StorageKind::Installed);
        assert_eq!(installed.data_dir, appdata.join("Orvyn"));
        assert!(installed.fallback_reason.is_none());

        // With portable.flag -> Portable beside executable
        fs::write(exe_dir.join("portable.flag"), b"1").unwrap();
        let portable = resolve_storage_info(Some(&exe_dir), Some(&appdata), false);
        assert_eq!(portable.kind, StorageKind::Portable);
        assert_eq!(portable.data_dir, exe_dir.join("data"));
        assert!(portable.fallback_reason.is_none());

        // Force portable via flag
        let exe_dir2 = root.join("OtherExe");
        fs::create_dir_all(&exe_dir2).unwrap();
        let forced = resolve_storage_info(Some(&exe_dir2), Some(&appdata), true);
        assert_eq!(forced.kind, StorageKind::Portable);
        assert_eq!(forced.data_dir, exe_dir2.join("data"));
    }

    #[test]
    fn workspace_switch_create_duplicate_and_delete_preserve_valid_active() {
        let mut cfg = ConfigV1::with_presets();
        assert_eq!(cfg.active_workspace, "general");
        let new_id = cfg.create_workspace("Design");
        assert!(cfg.workspaces.iter().any(|w| w.id == new_id));
        let dup_id = cfg.duplicate_workspace(&new_id).unwrap();
        assert!(cfg.workspaces.iter().any(|w| w.id == dup_id));
        cfg.active_workspace = dup_id.clone();
        assert!(cfg.delete_workspace(&dup_id));
        assert_eq!(cfg.active_workspace, "general");
        assert!(cfg.validate().is_empty());
    }

    #[test]
    fn validates_web_urls_and_windows_uri_schemes_safely() {
        assert_eq!(
            validate_action_url("https://github.com/siddiqui-furqan/Orvyn"),
            Ok(ActionUrlKind::Web)
        );
        assert_eq!(
            validate_action_url("http://localhost:8080/test"),
            Ok(ActionUrlKind::Web)
        );
        assert_eq!(
            validate_action_url("ms-settings:bluetooth"),
            Ok(ActionUrlKind::SystemOrAppUri)
        );
        assert_eq!(
            validate_action_url("ms-settings:"),
            Ok(ActionUrlKind::SystemOrAppUri)
        );
        assert_eq!(
            validate_action_url("vscode://file/C:/Users/Test"),
            Ok(ActionUrlKind::SystemOrAppUri)
        );
        assert!(validate_action_url("javascript:alert(1)").is_err());
        assert!(validate_action_url("file:///C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_action_url("ms-settings:../../bad").is_err());
        assert!(validate_action_url("https://").is_err());
        assert!(validate_action_url("").is_err());
    }

    #[test]
    fn sprint_a_config_migration_and_round_trip() {
        // Older TOML without wheel_animation or anim_speed should migrate with safe defaults
        let old_toml = r#"
schema_version = 2
active_workspace = "general"
trigger = "middle"

[settings]
theme = "system"
anim_open_ms = 200
anim_close_ms = 130
reduced_motion = false

[[workspaces]]
id = "general"
name = "General"
slices = []
"#;
        let mut cfg: ConfigV1 = toml::from_str(old_toml).expect("old config should deserialize");
        assert_eq!(cfg.settings.theme, "system");
        assert_eq!(cfg.settings.wheel_animation, WheelAnimStyle::Bloom);
        assert_eq!(cfg.settings.anim_speed, AnimSpeed::Normal);
        assert!(valid_theme("system"));

        // Verify effective theme resolves to concrete light or dark
        let eff = cfg.effective_theme();
        assert!(eff == "dark" || eff == "light");

        // Verify speed scaling and reduced-motion override
        cfg.settings.wheel_animation = WheelAnimStyle::Sweep;
        cfg.settings.anim_speed = AnimSpeed::Snappy;
        assert_eq!(
            (200.0 * cfg.settings.anim_speed.factor()).round() as u64,
            120
        );
        cfg.settings.anim_speed = AnimSpeed::Relaxed;
        assert_eq!(
            (200.0 * cfg.settings.anim_speed.factor()).round() as u64,
            310
        );
        cfg.settings.reduced_motion = true;
        assert_eq!(cfg.effective_anim_style(), WheelAnimStyle::None);
        assert_eq!(cfg.effective_open_ms(), 0);
        assert_eq!(cfg.effective_close_ms(), 0);

        // Verify full TOML round-trip persistence
        cfg.settings.reduced_motion = false;
        cfg.settings.wheel_animation = WheelAnimStyle::Cascade;
        let saved = toml::to_string(&cfg).expect("serialize");
        let reloaded: ConfigV1 = toml::from_str(&saved).expect("deserialize");
        assert_eq!(reloaded.settings.theme, "system");
        assert_eq!(reloaded.settings.wheel_animation, WheelAnimStyle::Cascade);
        assert_eq!(reloaded.settings.anim_speed, AnimSpeed::Relaxed);
    }
}
