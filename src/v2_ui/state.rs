use super::color_picker::ColorPickerState;
use crate::config::{Action, ConfigV1, IconMode, IconRef, Trigger, WheelSlice, Workspace};
use crate::discovery::DiscoveredApp;
use crate::icons::{self, SliceIcon};
use crate::render::TextEngine;
use crate::ui_design::ThemeTokens;
use crate::ui_theme::{FRect, ProcessMemoryInfo};
use crate::vector_icons;
use std::path::PathBuf;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::HWND;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    WheelEditor,
    Workspaces,
    Actions,
    Appearance,
    Input,
    Settings,
    Help,
    FileTools,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileToolsTab {
    Overview,
    Batch,
    Activity,
    Engines,
    Preferences,
}

impl FileToolsTab {
    pub const ALL: &'static [FileToolsTab] = &[
        FileToolsTab::Overview,
        FileToolsTab::Batch,
        FileToolsTab::Activity,
        FileToolsTab::Engines,
        FileToolsTab::Preferences,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FileToolsTab::Overview => "Overview",
            FileToolsTab::Batch => "Batch",
            FileToolsTab::Activity => "Activity",
            FileToolsTab::Engines => "Engines",
            FileToolsTab::Preferences => "Preferences",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityFilter {
    All,
    Running,
    Completed,
    Failed,
}

impl ActivityFilter {
    pub const ALL: &'static [ActivityFilter] = &[
        ActivityFilter::All,
        ActivityFilter::Running,
        ActivityFilter::Completed,
        ActivityFilter::Failed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ActivityFilter::All => "All",
            ActivityFilter::Running => "Running",
            ActivityFilter::Completed => "Completed",
            ActivityFilter::Failed => "Failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct StatusBanner {
    pub msg: String,
    pub is_err: bool,
    pub expires_at: std::time::Instant,
}

pub struct FileToolsUiState {
    pub tab: FileToolsTab,
    pub selected_files: Vec<PathBuf>,
    pub batch_files: Vec<PathBuf>,
    pub activity_filter: ActivityFilter,
    pub expanded_job_id: Option<String>,
    pub output_dir_override: Option<PathBuf>,
    pub jpeg_quality: u8,
    pub notify_on_complete: bool,
    pub status_banner: Option<StatusBanner>,
    pub ffmpeg_installing: bool,
    pub ffmpeg_status_msg: Option<(String, bool)>,
    pub winget_available: Option<bool>,
    pub cached_convert_ops: Vec<crate::file_tools::api::WheelOption>,
    pub cached_edit_ops: Vec<crate::file_tools::api::WheelOption>,
    pub cached_batch_ops: Vec<crate::file_tools::api::WheelOption>,
}

impl Default for FileToolsUiState {
    fn default() -> Self {
        Self {
            tab: FileToolsTab::Overview,
            selected_files: Vec::new(),
            batch_files: Vec::new(),
            activity_filter: ActivityFilter::All,
            expanded_job_id: None,
            output_dir_override: None,
            jpeg_quality: 88,
            notify_on_complete: true,
            status_banner: None,
            ffmpeg_installing: false,
            ffmpeg_status_msg: None,
            winget_available: None,
            cached_convert_ops: Vec::new(),
            cached_edit_ops: Vec::new(),
            cached_batch_ops: Vec::new(),
        }
    }
}

impl FileToolsUiState {
    /// Sets a transient status banner that auto-dismisses after 3.8s (info/success) or 4.8s (error).
    /// Newer messages immediately replace older ones.
    pub fn set_banner(&mut self, msg: impl Into<String>, is_err: bool) {
        let secs = if is_err { 4800 } else { 3800 };
        self.status_banner = Some(StatusBanner {
            msg: msg.into(),
            is_err,
            expires_at: std::time::Instant::now() + std::time::Duration::from_millis(secs),
        });
    }

    pub fn clear_banner(&mut self) {
        self.status_banner = None;
    }

    /// Returns the banner if it has not expired yet, clearing stale banners automatically.
    pub fn prune_expired_banner(&mut self) -> Option<(String, bool)> {
        if let Some(ref b) = self.status_banner {
            if std::time::Instant::now() >= b.expires_at {
                self.status_banner = None;
                return None;
            }
            return Some((b.msg.clone(), b.is_err));
        }
        None
    }

    pub fn refresh_ops(&mut self) {
        self.cached_convert_ops = crate::file_tools::api::compatible_convert_formats(&self.selected_files);
        self.cached_edit_ops = crate::file_tools::api::compatible_edit_tools(&self.selected_files);
        self.cached_batch_ops = crate::file_tools::api::compatible_convert_formats(&self.batch_files);
    }

    pub fn effective_output_dir(&self, fallback_src: Option<&std::path::Path>) -> PathBuf {
        if let Some(dir) = &self.output_dir_override {
            return dir.clone();
        }
        if let Some(p) = fallback_src.and_then(|s| s.parent()) {
            return p.to_path_buf();
        }
        std::env::var_os("USERPROFILE")
            .map(|h| PathBuf::from(h).join("Downloads"))
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

impl Page {
    pub const ALL: &'static [Page] = &[
        Page::Home,
        Page::WheelEditor,
        Page::Workspaces,
        Page::Actions,
        Page::Appearance,
        Page::Input,
        Page::Settings,
        Page::Help,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::WheelEditor => "Wheel Editor",
            Page::Workspaces => "Workspaces",
            Page::Actions => "Actions & Apps",
            Page::Appearance => "Appearance",
            Page::Input => "Input & Shortcuts",
            Page::Settings => "Settings",
            Page::Help => "Help & About",
            Page::FileTools => "File Tools",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Home => "Launcher status, active workspace, and live radial preview.",
            Page::WheelEditor => "Design slices, nested folders, icons, and actions.",
            Page::Workspaces => "Create and customize dedicated wheel contexts.",
            Page::Actions => "Add curated Windows shortcuts, URIs, and installed apps.",
            Page::Appearance => "Theme, accent color, wheel geometry, and motion.",
            Page::Input => "Mouse triggers, thresholds, hotkeys, and center hub.",
            Page::Settings => "Startup, storage mode, validation, and recovery.",
            Page::Help => "Guides, shortcuts reference, diagnostics, and about Orvyn.",
            Page::FileTools => "Convert, edit, batch-process files, and track activity.",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::WheelEditor => "app",
            Page::Workspaces => "workspace",
            Page::Actions => "search",
            Page::Appearance => "star",
            Page::Input => "bolt",
            Page::Settings => "settings",
            Page::Help => "orvyn",
            Page::FileTools => "file_tools",
        }
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Page::Home => "home overview status launcher wheel workspace memory ram",
            Page::WheelEditor => "wheel editor slice folder icon shortcut action reorder drag",
            Page::Workspaces => "workspace context profile accent hotkey switch duplicate",
            Page::Actions => "actions apps discovery start menu templates terminal screenshot",
            Page::Appearance => "appearance dark light theme accent hex size opacity blur spacing font labels",
            Page::Input => "input trigger middle xbutton hold flick direction pointer fullscreen hotkey center hub",
            Page::Settings => "settings startup autostart portable installed config reload reset restore",
            Page::Help => "help guide troubleshooting tour github version license",
            Page::FileTools => "file tools convert edit batch resize crop rotate watermark pdf zip archive extract activity queue history engines",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum EditId {
    GlobalSearch = 2001,
    SliceLabel = 2002,
    SliceDesc = 2003,
    SliceTarget = 2004,
    SliceArgs = 2005,
    SliceWorkDir = 2006,
    WsName = 2007,
    WsAccent = 2008,
    AccentHex = 2009,
    AppSearch = 2010,
    IconSearch = 2011,
    CenterTarget = 2012,
}

impl EditId {
    pub const ALL: &'static [EditId] = &[
        EditId::GlobalSearch,
        EditId::SliceLabel,
        EditId::SliceDesc,
        EditId::SliceTarget,
        EditId::SliceArgs,
        EditId::SliceWorkDir,
        EditId::WsName,
        EditId::WsAccent,
        EditId::AccentHex,
        EditId::AppSearch,
        EditId::IconSearch,
        EditId::CenterTarget,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorTab {
    Basic,
    Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    WheelSize,
    Opacity,
    BlurRadius,
    InnerRatio,
    IconSize,
    TileSpacing,
    FontSize,
    AnimOpen,
    AnimClose,
    HoldMs,
    FlickPx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownId {
    FontFamily,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordTarget {
    SliceShortcut,
    WheelHotkey,
    WorkspaceHotkey,
    CenterShortcut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteSlice(usize),
    DeleteWorkspace(usize),
    ResetSection(Page),
    RestoreAllDefaults,
}

#[derive(Clone, Debug)]
pub struct ConfirmDialog {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub danger: bool,
    pub action: ConfirmAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitId {
    // Shell
    Nav(Page),
    SearchResult(Page, Option<usize>),
    SidebarToggleWheel,
    SidebarTryWheel,
    HeaderPrimaryCta,
    HeaderRevert,
    // Home
    HomeToggleWheel,
    HomeTryWheel,
    HomeOpenEditor,
    HomeOpenWorkspaces,
    HomeOpenInput,
    HomeOpenAppearance,
    HomeOpenSettings,
    HomeOpenStudio,
    HomeSelectWorkspace(usize),
    HomeStartTour,
    // Wheel Editor
    EditorAddSlice,
    EditorAddFolder,
    EditorUndo,
    EditorRedo,
    EditorSelectSlice(usize),
    EditorMoveSliceUp(usize),
    EditorMoveSliceDown(usize),
    EditorDuplicateSlice(usize),
    EditorDeleteSlice(usize),
    EditorOpenFolder(usize),
    EditorBreadcrumb(usize), // 0 = root, 1.. = folder depth
    EditorTab(EditorTab),
    EditorActionKind(usize),
    EditorBrowseTarget,
    EditorBrowseWorkDir,
    EditorIconMode(IconMode),
    EditorOpenIconPicker,
    EditorCloseIconPicker,
    EditorCancelIconPicker,
    EditorResetIcon,
    EditorIconCategory(usize),
    EditorPickVectorIcon(usize),
    EditorBrowseCustomIcon,
    EditorRecordSliceShortcut,
    EditorSwitchWsTarget(usize),
    EditorPickWsPickerAction,
    // Workspaces
    WsSelect(usize),
    WsActivate(usize),
    WsEditSlices(usize),
    WsCreate,
    WsDuplicate(usize),
    WsDelete(usize),
    WsIcon(usize),
    WsAccentPreset(usize),
    WsPickCustomColor,
    WsRecordHotkey,
    WsClearHotkey,
    // Actions & Apps
    ActionsCategory(usize),
    ActionsAddTemplate(usize),
    ActionsAddApp(usize),
    ActionsRefreshApps,
    // Appearance
    AppTheme(usize),      // 0 = dark, 1 = light, 2 = system
    AppWheelStyle(usize), // 0.. = wheel tint style
    AppAccentPreset(usize),
    AppPickCustomColor,
    AppToggleShowIcons,
    AppToggleShowLabels,
    AppToggleAlwaysLabels,
    AppToggleReducedMotion,
    AppAnimStyle(usize),  // 0.. = WheelAnimStyle::ALL
    AppAnimSpeed(usize),  // 0.. = AnimSpeed::ALL
    AppReplayPreview,
    AppDropdown(DropdownId),
    // Input
    InputTrigger(Trigger),
    InputRecordCustomTrigger,
    InputRestoreDefaultTrigger,
    InputSelectionMode(usize),
    InputFullscreenPolicy(usize),
    InputWorkspaceSwitchMode(usize),
    InputToggleAllowInjected,
    InputRecordWheelHotkey,
    InputClearWheelHotkey,
    InputCenterAction(usize),
    InputRecordCenterShortcut,
    // Settings
    SettingsToggleAutostart,
    SettingsToggleShowOnLaunch,
    SettingsToggleAdvanced,
    SettingsOpenConfigFolder,
    SettingsReloadConfig,
    SettingsResetSection,
    SettingsRestoreAll,
    SettingsQuit,
    // Help
    HelpTopic(usize),
    HelpStartTour,
    HelpOpenGitHub,
    // File Tools (unified page)
    FtTab(FileToolsTab),
    FtAddFiles,
    FtClearFiles,
    FtRemoveFile(usize),
    FtRunConvert(usize),
    FtRunEdit(usize),
    FtBatchAddFiles,
    FtBatchClearFiles,
    FtBatchRemoveFile(usize),
    FtBatchRunConvert(usize),
    FtActivityFilter(ActivityFilter),
    FtJobToggleExpand(usize),
    FtJobCancel(usize),
    FtJobRetry(usize),
    FtJobOpenFolder(usize),
    FtJobCopyDetails(usize),
    FtOpenWindowsSecurity,
    FtBannerDismiss,
    FtClearFinishedJobs,
    FtEngineToggle(usize),
    FtInstallFfmpeg,
    FtFfmpegDownloadPage,
    FtRefreshEngines,
    FtPickOutputDir,
    FtResetOutputDir,
    FtQualityStep(i8),
    FtToggleNotify,
    FtResetPrefs,
    // Custom Color Picker Modal
    ColorPickerSv,
    ColorPickerHue,
    ColorPickerPreset(usize),
    ColorPickerCancel,
    ColorPickerApply,
    // Onboarding
    OnbPrev,
    OnbNext,
    OnbSkip,
    OnbFinish,
    OnbTryWheel,
    // Shared
    Slider(SliderKind),
    DropdownItem(usize),
    ConfirmCancel,
    ConfirmAccept,
}

pub struct V2State {
    pub hwnd: HWND,
    pub ctl_hwnd: HWND,
    pub cfg: ConfigV1,
    pub saved_cfg: ConfigV1,
    pub autostart: bool,
    pub hook_enabled: bool,
    pub hook_error: Option<String>,
    pub mem_info: ProcessMemoryInfo,

    pub active_page: Page,
    pub onboarding_active: bool,
    pub onboarding_step: usize,

    pub dpi: f32,
    pub pm: Option<Pixmap>,
    pub bgra: Vec<u8>,
    pub text: TextEngine,

    pub scroll_y: f32,
    pub max_scroll: f32,

    pub hovered: Option<HitId>,
    pub pressed: Option<HitId>,
    pub focused: Option<HitId>,
    pub hit_boxes: Vec<(FRect, HitId)>,
    pub focus_order: Vec<HitId>,
    pub tooltips: Vec<(FRect, &'static str)>,
    pub mouse_pos: (f32, f32),

    pub confirm: Option<ConfirmDialog>,
    pub dropdown: Option<DropdownId>,
    pub dropdown_anchor: Option<FRect>,
    pub dropdown_rects: Vec<(FRect, usize)>,
    pub dropdown_hover: Option<usize>,
    pub active_slider: Option<(SliderKind, FRect)>,

    // Edits
    pub edits: Vec<(EditId, HWND)>,
    pub edit_rects: Vec<(EditId, FRect)>,
    pub last_edit_geom: Vec<(EditId, i32, i32, i32, i32, bool)>,
    pub syncing_edits: bool,
    pub global_search: String,

    // Wheel preview
    pub preview_hover: Option<usize>,
    pub preview_center_hover: bool,
    pub preview_icons: Vec<SliceIcon>,
    pub preview_rect: Option<FRect>,
    pub preview_anim_start: Option<std::time::Instant>,

    // Wheel Editor
    pub editor_folder_path: Vec<usize>,
    pub editor_selected_slice: usize,
    pub editor_tab: EditorTab,
    pub icon_picker_open: bool,
    pub icon_picker_backup: Option<(IconMode, Option<IconRef>)>,
    pub icon_category: usize,
    pub icon_search: String,
    pub editor_row_rects: Vec<FRect>,
    pub editor_dragging_slice: Option<(usize, f32, usize)>,
    pub wheel_dragging: Option<(usize, f32, f32, usize)>,
    pub undo_stack: Vec<Vec<WheelSlice>>,
    pub redo_stack: Vec<Vec<WheelSlice>>,

    // Workspaces
    pub ws_selected: usize,

    // Actions & Apps
    pub actions_category: usize,
    pub app_search: String,
    pub discovered_apps: Vec<DiscoveredApp>,
    pub apps_loaded: bool,

    // Input
    pub trigger_test_rect: Option<FRect>,
    pub trigger_test_msg: Option<String>,
    pub recording_custom_trigger: bool,

    // Settings
    pub show_advanced_settings: bool,

    // Help
    pub help_topic: usize,

    // Unified File Tools
    pub ft: FileToolsUiState,

    // Custom HSV Color Picker Modal
    pub color_picker: Option<ColorPickerState>,

    // Recording
    pub recording: Option<RecordTarget>,
}

impl V2State {
    pub fn has_unsaved_changes(&self) -> bool {
        self.cfg != self.saved_cfg
    }

    pub fn push_undo(&mut self) {
        let snapshot = self.current_slices().to_vec();
        if self.undo_stack.len() >= 32 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
    }

    pub fn undo_slices(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let new_len = prev.len();
        let cur = self.current_slices().to_vec();
        self.redo_stack.push(cur);
        if let Some(list) = self.current_slices_mut() {
            *list = prev;
        } else {
            return false;
        }
        if self.editor_selected_slice >= new_len {
            self.editor_selected_slice = new_len.saturating_sub(1);
        }
        self.refresh_preview_icons();
        true
    }

    pub fn redo_slices(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let new_len = next.len();
        let cur = self.current_slices().to_vec();
        self.undo_stack.push(cur);
        if let Some(list) = self.current_slices_mut() {
            *list = next;
        } else {
            return false;
        }
        if self.editor_selected_slice >= new_len {
            self.editor_selected_slice = new_len.saturating_sub(1);
        }
        self.refresh_preview_icons();
        true
    }

    pub fn tokens(&self) -> ThemeTokens {
        let dark = self.is_dark();
        let accent = self.cfg.effective_accent_rgb();
        ThemeTokens::for_theme(dark, accent)
    }

    pub fn is_dark(&self) -> bool {
        self.cfg.effective_dark()
    }

    pub fn active_ws_index(&self) -> usize {
        self.cfg
            .workspaces
            .iter()
            .position(|w| w.id == self.cfg.active_workspace)
            .unwrap_or(0)
    }

    pub fn active_ws(&self) -> &Workspace {
        let idx = self.active_ws_index();
        &self.cfg.workspaces[idx]
    }

    pub fn active_ws_mut(&mut self) -> &mut Workspace {
        let idx = self.active_ws_index();
        &mut self.cfg.workspaces[idx]
    }

    pub fn current_slices(&self) -> &[WheelSlice] {
        slice_list_at(&self.active_ws().slices, &self.editor_folder_path)
    }

    pub fn current_slices_mut(&mut self) -> Option<&mut Vec<WheelSlice>> {
        let path = self.editor_folder_path.clone();
        slice_list_mut_at(&mut self.active_ws_mut().slices, &path)
    }

    pub fn current_slice(&self) -> Option<&WheelSlice> {
        self.current_slices().get(self.editor_selected_slice)
    }

    pub fn current_slice_mut(&mut self) -> Option<&mut WheelSlice> {
        let idx = self.editor_selected_slice;
        self.current_slices_mut().and_then(|v| v.get_mut(idx))
    }

    pub fn refresh_preview_icons(&mut self) {
        let slices = self.current_slices().to_vec();
        let show = self.cfg.settings.show_icons;
        let hwnd_raw = self.hwnd.0 as isize;
        self.preview_icons = icons::resolve_slice_icons(&slices, Some(hwnd_raw), show);
    }

    pub fn register_hit(&mut self, rect: FRect, id: HitId, focusable: bool) {
        self.hit_boxes.push((rect, id));
        if focusable {
            self.focus_order.push(id);
        }
    }

    pub fn register_tooltip(&mut self, rect: FRect, tip: &'static str) {
        self.tooltips.push((rect, tip));
    }

    pub fn is_hovered(&self, id: HitId) -> bool {
        self.hovered == Some(id)
    }

    pub fn is_pressed(&self, id: HitId) -> bool {
        self.pressed == Some(id)
    }

    pub fn is_focused(&self, id: HitId) -> bool {
        self.focused == Some(id)
    }

    pub fn folder_breadcrumb(&self) -> Vec<(usize, String)> {
        let mut out = vec![(0, "Root".to_string())];
        let mut list = &self.active_ws().slices;
        for (depth, &idx) in self.editor_folder_path.iter().enumerate() {
            if let Some(s) = list.get(idx) {
                out.push((depth + 1, s.label.clone()));
                list = &s.children;
            } else {
                break;
            }
        }
        out
    }
}

pub fn slice_list_at<'a>(slices: &'a [WheelSlice], path: &[usize]) -> &'a [WheelSlice] {
    let mut cur = slices;
    for &idx in path {
        if let Some(s) = cur.get(idx) {
            cur = &s.children;
        } else {
            return &[];
        }
    }
    cur
}

pub fn slice_list_mut_at<'a>(
    slices: &'a mut Vec<WheelSlice>,
    path: &[usize],
) -> Option<&'a mut Vec<WheelSlice>> {
    let mut cur = slices;
    for &idx in path {
        cur = &mut cur.get_mut(idx)?.children;
    }
    Some(cur)
}

pub fn trigger_display_name(t: Trigger) -> &'static str {
    match t {
        Trigger::Middle => "Middle Mouse",
        Trigger::XButton1 => "Mouse Back (X1)",
        Trigger::XButton2 => "Mouse Forward (X2)",
        Trigger::ShiftRight => "Shift + Right Hold",
    }
}

pub fn action_display_name(a: &Action) -> &'static str {
    match a {
        Action::Shortcut { .. } => "Keyboard Shortcut",
        Action::Launch { .. } | Action::Command { .. } => "Launch App",
        Action::OpenTarget { .. } => "Open File / Folder",
        Action::Url { .. } => "Web / URL",
        Action::Folder => "Nested Folder",
        Action::SwitchWorkspace { .. } => "Switch Workspace",
        Action::WorkspacePicker => "Workspace Picker",
        Action::LegacyCommand { .. } => "Legacy Command",
        Action::UnsupportedLegacy { .. } => "Unsupported Legacy",
    }
}

pub fn action_icon_name(a: &Action) -> &'static str {
    match a {
        Action::Shortcut { .. } => "bolt",
        Action::Launch { .. } | Action::Command { .. } => "app",
        Action::OpenTarget { .. } => "file",
        Action::Url { .. } => "globe",
        Action::Folder => "folder",
        Action::SwitchWorkspace { .. } | Action::WorkspacePicker => "workspace",
        _ => "settings",
    }
}

pub fn all_vector_icon_names() -> Vec<&'static str> {
    vector_icons::all_vector_icons()
        .iter()
        .map(|m| m.id)
        .collect()
}

pub fn make_unique_slice_id(existing: &[WheelSlice], base: &str) -> String {
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let base_id = if clean.trim_matches('_').is_empty() {
        "slice".to_string()
    } else {
        clean.trim_matches('_').to_string()
    };
    let mut candidate = base_id.clone();
    let mut n = 2;
    while existing.iter().any(|s| s.id == candidate) {
        candidate = format!("{base_id}_{n}");
        n += 1;
    }
    candidate
}

pub fn default_slice_for_action_kind(kind: usize, id: String) -> WheelSlice {
    let (label, icon_name, action) = match kind {
        0 => (
            "New Shortcut",
            "bolt",
            Action::Shortcut {
                chord: "ctrl+c".into(),
            },
        ),
        1 => (
            "New App",
            "app",
            Action::Launch {
                executable: PathBuf::from("notepad.exe"),
                args: Vec::new(),
                working_directory: None,
            },
        ),
        2 => (
            "Open Folder",
            "folder",
            Action::OpenTarget {
                target: PathBuf::from("C:\\"),
            },
        ),
        3 => (
            "Open Website",
            "globe",
            Action::Url {
                url: "https://example.com".into(),
            },
        ),
        4 => ("New Folder", "folder", Action::Folder),
        5 => (
            "Switch Workspace",
            "workspace",
            Action::SwitchWorkspace {
                workspace_id: "general".into(),
            },
        ),
        _ => ("Workspace Picker", "workspace", Action::WorkspacePicker),
    };
    WheelSlice {
        id,
        label: label.into(),
        description: None,
        icon: Some(IconRef::Builtin {
            name: icon_name.into(),
        }),
        icon_mode: IconMode::Auto,
        action,
        children: Vec::new(),
    }
}
