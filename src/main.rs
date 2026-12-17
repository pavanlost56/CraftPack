use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui;
use egui::{Color32, RichText};

mod settings;
mod toolbar;
use settings::mac;
mod archive;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
mod create;
mod extract;
mod test_archive;

use archive::{ArchiveEntry, ArchiveFormat, ArchivePassword};
use create::{
    Compression, CreateEvent, CreateFormat, CreateHandle, CreateOptions, CreateProgress,
    CreateSummary, ZipMethod, spawn_create,
};
use extract::{
    ExtractionEvent, ExtractionHandle, ExtractionLimits, ExtractionProgress, ExtractionSelection,
    ExtractionSummary, spawn_extraction,
};
use test_archive::{TestEvent, TestHandle, TestProgress, TestSummary, spawn_archive_test};

const ROW_HEIGHT: f32 = 24.0;
const ROW_HORIZONTAL_PADDING: f32 = 6.0;
const SIZE_COLUMN_WIDTH: f32 = 96.0;
const TYPE_COLUMN_WIDTH: f32 = 110.0;
const COMPRESSED_COLUMN_WIDTH: f32 = 130.0;
const SELECTED_ROW_FILL: Color32 = Color32::from_rgb(34, 75, 116);
const HOVERED_ROW_FILL: Color32 = Color32::from_rgb(43, 44, 48);
const PATH_TEXT_COLOR: Color32 = Color32::from_rgb(190, 193, 197);
const METADATA_TEXT_COLOR: Color32 = Color32::from_rgb(166, 169, 174);

fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("embedded CraftPack icon must be a valid PNG")
}

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    unsafe {
        mac::cp_prepare();
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CraftPack")
            .with_icon(app_icon())
            .with_inner_size([980.0, 640.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "CraftPack",
        options,
        Box::new(|cc| Ok(Box::new(CraftPackApp::new(cc)))),
    )
}

struct PendingLoad {
    password: ArchivePassword,
    cancel: Arc<AtomicBool>,
    path: PathBuf,
    receiver: Receiver<Result<Vec<ArchiveEntry>, String>>,
}

#[derive(Default)]
struct UnlockState {
    password: ArchivePassword,
    unlock: Option<PathBuf>,
    secret: zeroize::Zeroizing<String>,
    message: String,
}

fn password_field(ui: &mut egui::Ui, secret: &mut String, hint: &str) -> egui::Response {
    let mut field = egui::TextEdit::singleline(secret)
        .password(true)
        .desired_width(165.)
        .hint_text(hint)
        .show(ui);
    field.state.clear_undoer();
    field.state.store(ui.ctx(), field.response.id);
    field.response.response
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtractionScope {
    All,
    Selected,
}

#[derive(Debug)]
enum ExtractionStatus {
    Configuring,
    Running,
    Completed(ExtractionSummary),
    Failed(String),
}

struct ExtractionDialog {
    open: bool,
    decrypt_mode: bool,
    extract_into_folder: bool,
    overwrite_existing: bool,
    destination: String,
    password: zeroize::Zeroizing<String>,
    scope: ExtractionScope,
    progress: ExtractionProgress,
    status: ExtractionStatus,
    job: Option<ExtractionHandle>,
    cancelling: bool,
}

impl Default for ExtractionDialog {
    fn default() -> Self {
        Self {
            open: false,
            decrypt_mode: false,
            extract_into_folder: true,
            overwrite_existing: false,
            destination: String::new(),
            password: zeroize::Zeroizing::new(String::new()),
            scope: ExtractionScope::All,
            progress: ExtractionProgress::default(),
            status: ExtractionStatus::Configuring,
            job: None,
            cancelling: false,
        }
    }
}

#[derive(Debug)]
enum TestStatus {
    Configuring,
    Running,
    Completed(TestSummary),
    Failed(String),
}

struct TestDialog {
    open: bool,
    progress: TestProgress,
    status: TestStatus,
    job: Option<TestHandle>,
    cancelling: bool,
}

impl Default for TestDialog {
    fn default() -> Self {
        Self {
            open: false,
            progress: TestProgress::default(),
            status: TestStatus::Configuring,
            job: None,
            cancelling: false,
        }
    }
}

impl TestDialog {
    fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

#[derive(Debug)]
enum CreateStatus {
    Cancelled,
    Configuring,
    Running,
    Completed(CreateSummary),
    Failed(String),
}

struct CreateDialog {
    require_key: bool,
    secret: zeroize::Zeroizing<String>,
    confirm: zeroize::Zeroizing<String>,
    open: bool,
    format: CreateFormat,
    method: ZipMethod,
    level: i32,
    output: String,
    custom_output: bool,
    sources: Vec<PathBuf>,
    progress: CreateProgress,
    status: CreateStatus,
    job: Option<CreateHandle>,
    cancelling: bool,
}

impl Default for CreateDialog {
    fn default() -> Self {
        Self {
            open: false,
            require_key: false,
            format: CreateFormat::default(),
            method: ZipMethod::default(),
            secret: Default::default(),
            confirm: Default::default(),
            level: 6,
            output: String::new(),
            custom_output: false,
            sources: Vec::new(),
            progress: CreateProgress::default(),
            status: CreateStatus::Configuring,
            job: None,
            cancelling: false,
        }
    }
}

impl CreateDialog {
    fn output_error(&self) -> Option<String> {
        let path = self.output.trim();
        if path.is_empty() {
            return Some("Choose where to save the archive.".into());
        }
        if self.format == CreateFormat::SevenZ
            && (self.secret.len() > 120 || self.secret.chars().any(char::is_control))
        {
            return Some(
                "Choose a password of at most 120 UTF-8 bytes without control characters.".into(),
            );
        }
        if self.format == CreateFormat::SevenZ && self.require_key && self.secret.is_empty() {
            return Some("Enter a password for this 7Z archive.".into());
        }
        if self.format == CreateFormat::SevenZ && self.secret != self.confirm {
            return Some("Passwords do not match.".into());
        }
        let suffix = format!(".{}", self.format.extension());
        if !path.to_ascii_lowercase().ends_with(&suffix) {
            return Some(format!(
                "Use a {suffix} filename for {} output.",
                self.format.label()
            ));
        }
        None
    }

    fn compression(&self) -> Compression {
        Compression::new(self.format, self.method, self.level)
    }

    fn show_compression(&mut self, ui: &mut egui::Ui) {
        let previous = (self.format, self.method);
        ui.horizontal(|ui| {
            ui.label("Format");
            egui::ComboBox::from_id_salt("create-format")
                .selected_text(self.format.label())
                .width(175.0)
                .show_ui(ui, |ui| {
                    for format in CreateFormat::ALL {
                        if ui
                            .selectable_value(&mut self.format, format, format.label())
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
            if self.format == CreateFormat::Zip {
                ui.label("Method");
                egui::ComboBox::from_id_salt("zip-method")
                    .selected_text(self.method.label())
                    .show_ui(ui, |ui| {
                        for method in ZipMethod::ALL {
                            if ui
                                .selectable_value(&mut self.method, method, method.label())
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            }
        });
        let compression = self.compression();
        let presets = compression.presets();
        if previous != (self.format, self.method) {
            self.level = presets[1];
            self.secret = Default::default();
            self.confirm = Default::default();
        }
        if self.format == CreateFormat::SevenZ {
            ui.horizontal(|ui| {
                ui.label("Password");
                password_field(
                    ui,
                    &mut self.secret,
                    if self.require_key {
                        "Required"
                    } else {
                        "Optional"
                    },
                );
                password_field(ui, &mut self.confirm, "Confirm password");
            });
        }
        if let Some((_, range)) = compression.levels() {
            ui.horizontal(|ui| {
                for (label, value) in ["Fast", "Normal", "Best"].into_iter().zip(presets) {
                    ui.selectable_value(&mut self.level, value, label);
                }
                ui.separator();
                ui.label("Level");
                ui.add(egui::Slider::new(&mut self.level, range));
            });
        }
        if self.format == CreateFormat::Zip
            && matches!(self.method, ZipMethod::Bzip2 | ZipMethod::Zstd)
        {
            ui.small("Some ZIP readers require Deflate or Store.");
        }
        match self.compression() {
            Compression::ZipStore | Compression::Tar => {
                ui.small("Files will be stored without compression.");
            }
            Compression::Zstd(_) | Compression::ZipZstd(_) => {
                ui.small("Negative levels favor speed. Zero uses the library default. High levels use more memory.");
            }
            Compression::Xz(_) => {
                ui.small("High XZ presets can require substantial memory.");
            }
            _ => {}
        }
    }

    fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

impl BrowsingState {
    fn new() -> Self {
        Self {
            current_dir: String::new(),
            back_history: Vec::new(),
            forward_history: Vec::new(),
        }
    }

    /// The current directory path ending with '/' (empty string for root).
    #[allow(dead_code)]
    fn current_dir_path(&self) -> String {
        if self.current_dir.is_empty() {
            String::new()
        } else {
            self.current_dir.clone()
        }
    }

    /// The current directory prefix without trailing slash (empty string for root).
    fn current_dir_prefix(&self) -> String {
        if self.current_dir.is_empty() {
            String::new()
        } else {
            self.current_dir.trim_end_matches('/').to_owned()
        }
    }

    /// Record visiting a new directory: push current to back, clear forward, set new current.
    fn navigate_to(&mut self, new_dir: String) {
        if self.current_dir != new_dir {
            self.back_history.push(self.current_dir.clone());
            self.forward_history.clear();
            self.current_dir = new_dir;
        }
    }

    /// Go back one directory. Returns true if successful (at root means no back).
    fn go_back(&mut self) -> bool {
        match self.back_history.pop() {
            Some(back) => {
                let current = self.current_dir.clone();
                self.forward_history.push(current);
                self.current_dir = back;
                true
            }
            None => false,
        }
    }

    /// Go forward one directory. Returns true if successful (empty forward means no forward).
    fn go_forward(&mut self) -> bool {
        match self.forward_history.pop() {
            Some(forward) => {
                let current = self.current_dir.clone();
                self.back_history.push(current);
                self.current_dir = forward;
                true
            }
            None => false,
        }
    }

    /// Go up one directory level. Returns true if successful (already at root returns false).
    fn go_up(&mut self) -> bool {
        let prefix = self.current_dir_prefix();
        if prefix.is_empty() {
            return false; // already at root
        }
        let parent = match prefix.rfind('/') {
            Some(index) => prefix[..index].to_owned() + "/",
            None => String::new(),
        };
        self.navigate_to(parent);
        true
    }
}

#[derive(Debug, Clone)]
struct BrowsingState {
    /// Relative directory path within the archive we're currently browsing,
    /// e.g. "Music/" or "Music/Climber Playlist/". Empty string means root.
    current_dir: String,
    /// History of visited directories for Back/Forward navigation.
    back_history: Vec<String>,
    forward_history: Vec<String>,
}

impl ExtractionDialog {
    fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

struct CraftPackApp {
    settings: settings::Settings,
    logo: Option<egui::TextureHandle>,
    closing: bool,
    unlock: UnlockState,
    archive_path: Option<PathBuf>,
    archive_format: Option<ArchiveFormat>,
    entries: Vec<ArchiveEntry>,
    search: String,
    status: String,
    selected_names: HashSet<String>,
    selection_anchor: Option<String>,
    pending_load: Option<PendingLoad>,
    extraction: ExtractionDialog,
    test: TestDialog,
    create: CreateDialog,
    show_hidden_system_files: bool,
    /// Hierarchical browsing state.
    browsing: BrowsingState,
}

impl CraftPackApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::setup_theme(&cc.egui_ctx);
        #[cfg(target_os = "macos")]
        {
            let mut app = Self::empty();
            app.install_menu(&cc.egui_ctx);
            app
        }
        #[cfg(not(target_os = "macos"))]
        Self::empty()
    }

    fn empty() -> Self {
        Self {
            settings: Default::default(),
            logo: None,
            closing: false,
            unlock: Default::default(),
            archive_path: None,
            archive_format: None,
            entries: Vec::new(),
            search: String::new(),
            status: "Ready".to_owned(),
            selected_names: HashSet::new(),
            selection_anchor: None,
            pending_load: None,
            extraction: ExtractionDialog::default(),
            test: TestDialog::default(),
            create: CreateDialog::default(),
            show_hidden_system_files: false,
            browsing: BrowsingState::new(),
        }
    }

    fn setup_theme(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(29, 30, 32);
        visuals.window_fill = Color32::from_rgb(35, 36, 39);
        visuals.extreme_bg_color = Color32::from_rgb(20, 21, 23);
        visuals.faint_bg_color = Color32::from_rgb(39, 40, 43);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(49, 50, 53);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(65, 67, 71);
        visuals.widgets.active.bg_fill = Color32::from_rgb(0, 112, 190);
        visuals.selection.bg_fill = Color32::from_rgb(0, 105, 180);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(205, 207, 210);
        ctx.set_visuals(visuals);
        ctx.style_mut_of(egui::Theme::Dark, |style| {
            style.spacing.item_spacing = egui::vec2(6.0, 4.0);
            style.spacing.button_padding = egui::vec2(9.0, 4.0);
            style.spacing.interact_size = egui::vec2(0.0, 27.0);
        });
    }

    fn open_archive(&mut self) {
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before opening another archive.".to_owned();
            return;
        }
        if self.test.is_running() {
            self.status =
                "Cancel the active archive test before opening another archive.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before opening an archive.".to_owned();
            return;
        }
        if self.pending_load.is_some() {
            self.status = "An archive is already loading.".to_owned();
            return;
        }

        let Some(path) = rfd::FileDialog::new()
            .set_title("Open an archive to browse or extract")
            .add_filter("Archives", ArchiveFormat::OPEN_EXTENSIONS)
            .pick_file()
        else {
            return;
        };

        self.begin_load(path);
    }

    fn begin_load(&mut self, path: PathBuf) {
        self.begin_load_with_password(path, Default::default());
    }

    fn begin_load_with_password(&mut self, path: PathBuf, password: ArchivePassword) {
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before loading an archive.".to_owned();
            return;
        }
        if self.test.is_running() {
            self.status = "Cancel the active archive test before loading an archive.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before loading an archive.".to_owned();
            return;
        }

        let load_path = path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let key = password.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = archive::list_with_password(&load_path, &key, &stop)
                .map_err(|error| format!("{error:#}"));
            let _ = sender.send(result);
        });

        self.status = format!("Loading {}...", path.display());
        self.pending_load = Some(PendingLoad {
            path,
            receiver,
            cancel,
            password,
        });
    }

    fn poll_load(&mut self, ctx: &egui::Context) {
        let result = match self.pending_load.as_ref() {
            Some(pending) => pending.receiver.try_recv(),
            None => return,
        };

        match result {
            Ok(result) => {
                let Some(pending) = self.pending_load.take() else {
                    return;
                };
                match result {
                    Ok(entries) => {
                        self.unlock.password = pending.password;
                        self.finish_load(pending.path, entries)
                    }
                    Err(e) if e == archive::PASSWORD_REQUIRED => {
                        self.status = "Password required.".into();
                        self.unlock.message = if pending.password.is_empty() {
                            String::new()
                        } else {
                            "Incorrect password. Try again.".into()
                        };
                        self.unlock.unlock = Some(pending.path);
                    }
                    Err(error) => self.status = format!("Could not open archive: {error}"),
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_load = None;
                self.status = "Archive loading failed unexpectedly.".to_owned();
            }
        }
    }

    fn finish_load(&mut self, path: PathBuf, entries: Vec<ArchiveEntry>) {
        let count = entries.len();
        let same_archive = self.archive_path.as_deref() == Some(path.as_path());
        let format = ArchiveFormat::detect(&path)
            .ok()
            .or_else(|| ArchiveFormat::from_path(&path));
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Archive")
            .to_owned();

        if !same_archive {
            self.extraction = self.settings.extraction(&path);
            self.test.open = false;
        }
        self.archive_path = Some(path);
        self.archive_format = format;
        self.entries = entries;
        self.browsing = BrowsingState::new(); // reset browsing for new archive
        self.test.status = TestStatus::Configuring;
        self.test.progress = TestProgress::default();
        self.test.cancelling = false;

        if same_archive {
            retain_existing_selections(
                &mut self.selected_names,
                &mut self.selection_anchor,
                &self.entries,
            );
        } else {
            self.selected_names.clear();
            self.selection_anchor = None;
            self.search.clear();
        }

        let noun = if count == 1 { "entry" } else { "entries" };
        self.status = format!("Opened {filename} — {count} {noun}");
        if self.settings.prompt && !same_archive && !self.create.open {
            self.open_extraction_dialog();
        }
    }

    fn refresh_archive(&mut self) {
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before refreshing.".to_owned();
            return;
        }
        if self.test.is_running() {
            self.status = "Cancel the active archive test before refreshing.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before refreshing.".to_owned();
            return;
        }
        let Some(path) = self.archive_path.clone() else {
            return;
        };
        if self.pending_load.is_some() {
            return;
        }
        self.begin_load_with_password(path, self.unlock.password.clone());
    }

    fn close_archive(&mut self) {
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before closing the archive.".to_owned();
            return;
        }
        if self.test.is_running() {
            self.status = "Cancel the active archive test before closing the archive.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before closing the archive.".to_owned();
            return;
        }
        if let Some(pending) = self.pending_load.take() {
            pending.cancel.store(true, Ordering::Relaxed);
        }
        self.unlock.password = Default::default();
        self.extraction = Default::default();
        self.archive_path = None;
        self.archive_format = None;
        self.entries.clear();
        self.selected_names.clear();
        self.selection_anchor = None;
        self.search.clear();
        self.browsing = BrowsingState::new();
        self.test.status = TestStatus::Configuring;
        self.test.progress = TestProgress::default();
        self.test.cancelling = false;
        self.status = "Archive closed".to_owned();
    }

    fn open_extraction_dialog(&mut self) {
        let Some(path) = self.archive_path.clone() else {
            self.status = "Open an archive first.".to_owned();
            return;
        };
        if self.test.is_running() {
            self.status = "Cancel the active archive test before extracting.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before extracting.".to_owned();
            return;
        }
        if self.pending_load.is_some() {
            self.status = "Wait for the archive listing to finish loading.".to_owned();
            return;
        }

        self.extraction.open = true;
        if !self.extraction.is_running() {
            self.extraction.decrypt_mode = false;
            self.extraction.scope = if self.selected_names.is_empty() {
                ExtractionScope::All
            } else {
                ExtractionScope::Selected
            };
            self.extraction.status = ExtractionStatus::Configuring;
            self.extraction.progress = ExtractionProgress::default();
            self.extraction.cancelling = false;
            if self.extraction.password.is_empty() && !self.unlock.password.is_empty() {
                self.extraction.password = (*self.unlock.password).clone();
            }
            if self.extraction.destination.trim().is_empty() {
                self.extraction.destination = default_extraction_base(&path).display().to_string();
            }
        }
    }

    fn open_decrypt_dialog(&mut self) {
        let Some(path) = self.archive_path.clone() else {
            self.status = "Open an archive before decrypting.".to_owned();
            return;
        };

        self.extraction.open = true;
        if !self.extraction.is_running() {
            self.extraction.decrypt_mode = true;
            self.extraction.scope = if self.selected_names.is_empty() {
                ExtractionScope::All
            } else {
                ExtractionScope::Selected
            };
            self.extraction.status = ExtractionStatus::Configuring;
            self.extraction.progress = ExtractionProgress::default();
            self.extraction.cancelling = false;
            if self.extraction.password.is_empty() && !self.unlock.password.is_empty() {
                self.extraction.password = (*self.unlock.password).clone();
            }
            if self.extraction.destination.trim().is_empty() {
                self.extraction.destination = default_extraction_base(&path).display().to_string();
            }
        }
    }

    fn start_extraction(&mut self) {
        if self.extraction.is_running() {
            return;
        }
        if self.test.is_running() {
            self.extraction.status = ExtractionStatus::Failed(
                "Cancel the active archive test before extracting.".to_owned(),
            );
            return;
        }
        if self.create.is_running() {
            self.extraction.status = ExtractionStatus::Failed(
                "Cancel the active compression before extracting.".to_owned(),
            );
            return;
        }
        let Some(archive) = self.archive_path.clone() else {
            self.extraction.status = ExtractionStatus::Failed("Open an archive first.".to_owned());
            return;
        };

        let destination = self.extraction.destination.trim().to_owned();
        if destination.is_empty() {
            self.extraction.status =
                ExtractionStatus::Failed("Choose a destination directory.".to_owned());
            return;
        }

        let selection = match self.extraction.scope {
            ExtractionScope::All => ExtractionSelection::All,
            ExtractionScope::Selected => {
                if self.selected_names.is_empty() {
                    self.extraction.status = ExtractionStatus::Failed(
                        "Select one or more archive entries before extracting.".to_owned(),
                    );
                    return;
                }
                ExtractionSelection::Selected(expand_selection_for_extraction(
                    &self.selected_names,
                    &self.entries,
                ))
            }
        };

        if self.extraction.decrypt_mode && self.extraction.password.is_empty() {
            self.extraction.status =
                ExtractionStatus::Failed("Enter a password to decrypt.".to_owned());
            return;
        }

        let password = if self.extraction.password.is_empty() {
            self.unlock.password.clone()
        } else {
            let password = Arc::new(self.extraction.password.clone());
            if matches!(
                self.archive_format,
                Some(ArchiveFormat::Zip | ArchiveFormat::SevenZ | ArchiveFormat::Rar)
            ) {
                self.unlock.password = password.clone();
            }
            password
        };

        let target_destination = resolved_extraction_destination(
            &archive,
            Path::new(&destination),
            self.extraction.extract_into_folder,
        );
        let target_display = target_destination.display().to_string();

        let handle = spawn_extraction(
            archive,
            target_destination,
            selection,
            ExtractionLimits {
                overwrite_existing: self.extraction.overwrite_existing,
                ..self.settings.limits.clone()
            },
            password,
        );

        self.extraction.job = Some(handle);
        self.extraction.status = ExtractionStatus::Running;
        self.extraction.cancelling = false;
        self.extraction.progress = ExtractionProgress::default();
        self.status = format!("Extracting to {target_display}...");
    }

    fn poll_extraction(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        let mut disconnected = false;

        {
            let Some(job) = self.extraction.job.as_ref() else {
                return;
            };

            loop {
                match job.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(50));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        if events.is_empty() && !disconnected {
            return;
        }

        let mut terminal = false;
        for event in events {
            match event {
                ExtractionEvent::Started {
                    total_files,
                    total_bytes,
                } => {
                    self.extraction.progress.total_files = total_files;
                    self.extraction.progress.total_bytes = total_bytes;
                }
                ExtractionEvent::Progress(progress) => {
                    self.extraction.progress = progress;
                }
                ExtractionEvent::Finished(summary) => {
                    terminal = true;
                    self.extraction.cancelling = false;
                    self.extraction.progress.current_file.clear();
                    self.extraction.progress.extracted_files = summary.files_extracted;
                    self.extraction.progress.bytes_written = summary.bytes_written;
                    if !summary.cancelled
                        && summary.files_extracted > 0
                        && let Some(archive) = &self.archive_path
                    {
                        let target = resolved_extraction_destination(
                            archive,
                            Path::new(self.extraction.destination.trim()),
                            self.extraction.extract_into_folder,
                        );
                        mac::finished(&target, self.settings.reveal_extract, true);
                    }
                    self.status = extraction_summary_message(&summary);
                    self.extraction.status = ExtractionStatus::Completed(summary);
                }
                ExtractionEvent::Failed(message) => {
                    terminal = true;
                    self.extraction.cancelling = false;
                    self.status = format!("Extraction failed: {message}");
                    self.extraction.status = ExtractionStatus::Failed(message);
                }
            }
        }

        if terminal || disconnected {
            self.extraction.job = None;
            if disconnected && !terminal {
                self.extraction.cancelling = false;
                let message = "Extraction worker stopped unexpectedly.".to_owned();
                self.status = format!("Extraction failed: {message}");
                self.extraction.status = ExtractionStatus::Failed(message);
            }
        }
    }

    fn open_test_dialog(&mut self) {
        if self.archive_path.is_none() {
            self.status = "Open an archive first.".to_owned();
            return;
        }
        if self.pending_load.is_some() {
            self.status = "Wait for the archive listing to finish loading.".to_owned();
            return;
        }
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before testing the archive.".to_owned();
            return;
        }
        if self.create.is_running() {
            self.status = "Cancel the active compression before testing an archive.".to_owned();
            return;
        }

        self.test.open = true;
        if !self.test.is_running() {
            self.test.status = TestStatus::Configuring;
            self.test.progress = TestProgress::default();
            self.test.cancelling = false;
        }
    }

    fn start_archive_test(&mut self) {
        if self.test.is_running() {
            return;
        }
        let Some(archive) = self.archive_path.clone() else {
            self.test.status = TestStatus::Failed("Open an archive first.".to_owned());
            return;
        };
        if self.extraction.is_running() {
            self.test.status = TestStatus::Failed(
                "Cancel the active extraction before testing the archive.".to_owned(),
            );
            return;
        }
        if self.create.is_running() {
            self.test.status = TestStatus::Failed(
                "Cancel the active compression before testing an archive.".to_owned(),
            );
            return;
        }
        if self.pending_load.is_some() {
            self.test.status =
                TestStatus::Failed("Wait for the archive listing to finish loading.".to_owned());
            return;
        }

        let handle = spawn_archive_test(archive, self.unlock.password.clone());
        self.test.job = Some(handle);
        self.test.status = TestStatus::Running;
        self.test.cancelling = false;
        self.test.progress = TestProgress::default();
        self.status = "Testing archive integrity...".to_owned();
    }

    fn poll_archive_test(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        let mut disconnected = false;

        {
            let Some(job) = self.test.job.as_ref() else {
                return;
            };

            loop {
                match job.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(50));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        if events.is_empty() && !disconnected {
            return;
        }

        let mut terminal = false;
        for event in events {
            match event {
                TestEvent::Started {
                    total_files,
                    total_bytes,
                    directories_skipped,
                } => {
                    self.test.progress.total_files = total_files;
                    self.test.progress.total_bytes = total_bytes;
                    self.test.progress.directories_skipped = directories_skipped;
                }
                TestEvent::Progress(progress) => {
                    self.test.progress = progress;
                }
                TestEvent::Finished(summary) => {
                    terminal = true;
                    self.test.cancelling = false;
                    self.test.progress.current_file.clear();
                    self.test.progress.files_checked = summary.files_checked;
                    self.test.progress.bytes_processed = summary.bytes_checked;
                    self.test.progress.directories_skipped = summary.directories_skipped;
                    self.status = test_summary_message(&summary);
                    self.test.status = TestStatus::Completed(summary);
                }
                TestEvent::Failed(message) => {
                    terminal = true;
                    self.test.cancelling = false;
                    self.status = format!("Archive test failed: {message}");
                    self.test.status = TestStatus::Failed(message);
                }
            }
        }

        if terminal || disconnected {
            self.test.job = None;
            if disconnected && !terminal {
                self.test.cancelling = false;
                let message = "Archive test worker stopped unexpectedly.".to_owned();
                self.status = format!("Archive test failed: {message}");
                self.test.status = TestStatus::Failed(message);
            }
        }
    }

    fn open_create_dialog(&mut self) {
        if self.pending_load.is_some() {
            self.status = "Wait for the archive listing to finish loading.".to_owned();
            return;
        }
        if self.extraction.is_running() {
            self.status = "Cancel the active extraction before creating an archive.".to_owned();
            return;
        }
        if self.test.is_running() {
            self.status = "Cancel the active archive test before creating an archive.".to_owned();
            return;
        }

        if !self.create.open
            && (matches!(self.create.status, CreateStatus::Completed(_))
                || self.create.sources.is_empty() && self.create.output.is_empty())
        {
            self.create = self.settings.creation();
        }
        self.extraction.open = false;
        self.test.open = false;
        self.create.open = true;
        if !self.create.is_running() {
            self.create.status = CreateStatus::Configuring;
            self.create.progress = CreateProgress::default();
            self.create.cancelling = false;
        }
    }

    fn add_create_files(&mut self) {
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Add files to compress")
            .pick_files()
        else {
            return;
        };

        for path in paths {
            if !self.create.sources.iter().any(|source| source == &path) {
                self.create.sources.push(path);
            }
        }
        self.refresh_create_output();
    }

    fn add_create_folder(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Add a folder to compress")
            .pick_folder()
        else {
            return;
        };

        if !self.create.sources.iter().any(|source| source == &path) {
            self.create.sources.push(path);
        }
        self.refresh_create_output();
    }

    fn refresh_create_output(&mut self) {
        if !self.create.custom_output {
            self.create.output = self.default_create_output();
        }
        self.create.status = CreateStatus::Configuring;
    }

    fn default_create_output(&self) -> String {
        let Some(first) = self.create.sources.first() else {
            return String::new();
        };

        let is_dir = std::fs::metadata(first)
            .map(|metadata| metadata.is_dir())
            .unwrap_or(false);
        let stem = if is_dir {
            first
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        } else {
            first
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        }
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "archive".to_owned());

        let parent = first
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));

        let stem = if self.settings.parent && self.create.sources.len() > 1 {
            parent.file_name().and_then(|n| n.to_str()).unwrap_or(&stem)
        } else {
            &stem
        };
        self.settings
            .save_to
            .as_deref()
            .unwrap_or(parent)
            .join(format!("{stem}.{}", self.create.format.extension()))
            .display()
            .to_string()
    }

    fn update_create_extension(&mut self) {
        let trimmed = self.create.output.trim();
        if trimmed.is_empty() {
            return;
        }

        let path = PathBuf::from(trimmed);
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            return;
        };

        let mut base = name.clone();
        for format in CreateFormat::ALL {
            let suffix = format!(".{}", format.extension());
            if name.to_ascii_lowercase().ends_with(&suffix) && name.len() > suffix.len() {
                base.truncate(name.len() - suffix.len());
                break;
            }
        }

        let new_name = format!("{base}.{}", self.create.format.extension());
        self.create.output = path.with_file_name(new_name).display().to_string();
    }

    fn browse_create_output(&mut self) {
        let suggested = if self.create.output.trim().is_empty() {
            self.default_create_output()
        } else {
            self.create.output.trim().to_owned()
        };
        let suggested_path = PathBuf::from(&suggested);

        let mut dialog = rfd::FileDialog::new().set_title("Save archive as");
        if let Some(parent) = suggested_path.parent()
            && parent.is_dir()
        {
            dialog = dialog.set_directory(parent);
        }
        if let Some(name) = suggested_path.file_name().and_then(|name| name.to_str()) {
            dialog = dialog.set_file_name(name);
        }

        if let Some(path) = dialog.save_file() {
            self.create.output = path.display().to_string();
            self.create.custom_output = true;
        }
    }

    fn start_creation(&mut self) {
        if self.create.is_running() {
            return;
        }
        if self.create.sources.is_empty() {
            self.create.status =
                CreateStatus::Failed("Add at least one file or folder to compress.".to_owned());
            return;
        }

        let output = self.create.output.trim().to_owned();
        if let Some(reason) = self.create.output_error() {
            self.create.status = CreateStatus::Failed(reason);
            return;
        }
        let output_path = PathBuf::from(&output);
        if output_path.exists() {
            self.create.status = CreateStatus::Failed(format!(
                "An archive already exists at {output}. Choose a different name."
            ));
            return;
        }

        let handle = spawn_create(
            output_path.clone(),
            self.create.compression(),
            self.create.sources.clone(),
            CreateOptions {
                password: Arc::new(self.create.secret.clone()),
                exclude_metadata: self.settings.exclude,
                verify: self.settings.verify,
            },
        );

        self.create.job = Some(handle);
        self.create.status = CreateStatus::Running;
        self.create.cancelling = false;
        self.create.progress = CreateProgress::default();
        self.status = format!("Creating {}...", output_path.display());
    }

    fn poll_creation(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        let mut disconnected = false;

        {
            let Some(job) = self.create.job.as_ref() else {
                return;
            };

            loop {
                match job.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(50));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        if events.is_empty() && !disconnected {
            return;
        }

        let mut terminal = false;
        let mut created_output = None;
        for event in events {
            match event {
                CreateEvent::Started {
                    total_files,
                    total_bytes,
                } => {
                    self.create.progress.total_files = total_files;
                    self.create.progress.total_bytes = total_bytes;
                }
                CreateEvent::Progress(progress) => {
                    self.create.progress = progress;
                }
                CreateEvent::Finished(summary) => {
                    terminal = true;
                    self.create.cancelling = false;
                    self.create.progress.current_file.clear();
                    self.create.progress.processed_files = summary.files_added;
                    self.create.progress.directories_added = summary.directories_added;
                    self.create.progress.bytes_written = summary.bytes_written;
                    self.status = create_summary_message(&summary);
                    let actual = summary
                        .first_volume
                        .clone()
                        .unwrap_or_else(|| PathBuf::from(self.create.output.trim()));
                    mac::finished(&actual, self.settings.reveal_create, false);
                    self.create.output = actual.display().to_string();
                    self.create.status = CreateStatus::Completed(summary);
                    created_output = Some(actual);
                }
                CreateEvent::Failed(message) => {
                    terminal = true;
                    if self.create.cancelling && message.contains("cancelled") {
                        self.create.cancelling = false;
                        self.create.status = CreateStatus::Cancelled;
                        self.status = "Archive creation cancelled.".into();
                        continue;
                    }
                    self.create.cancelling = false;
                    self.status = format!("Archive creation failed: {message}");
                    self.create.status = CreateStatus::Failed(message);
                }
            }
        }

        if terminal || disconnected {
            self.create.job = None;
            if disconnected && !terminal {
                self.create.cancelling = false;
                let message = "Compression worker stopped unexpectedly.".to_owned();
                self.status = format!("Archive creation failed: {message}");
                self.create.status = CreateStatus::Failed(message);
            }
        }

        if let Some(path) = created_output
            && !path.as_os_str().is_empty()
        {
            self.create.confirm = Default::default();
            let key = Arc::new(std::mem::take(&mut self.create.secret));
            self.begin_load_with_password(path, key);
        }
    }

    fn show_create_dialog(&mut self, ctx: &egui::Context) {
        if !self.create.open {
            return;
        }

        let mut open = true;
        egui::Window::new("Create Archive")
            .collapsible(false)
            .resizable(false)
            .default_width(580.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .open(&mut open)
            .show(ctx, |ui| {
                self.show_create_dialog_contents(ui);
            });

        // Keep the dialog visible while compression runs so Cancel stays reachable.
        self.create.open = self.create.open && (open || self.create.is_running());
        if !self.create.open {
            self.create.secret = Default::default();
            self.create.confirm = Default::default();
        }
    }

    fn show_create_dialog_contents(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(560.0);
        let running = self.create.is_running();

        ui.spacing_mut().item_spacing.y = 7.0;
        if matches!(self.create.status, CreateStatus::Completed(_)) {
            self.show_create_status(ui);
            ui.add(egui::Label::new(&self.create.output).truncate())
                .on_hover_text(&self.create.output);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Create another").clicked() {
                    self.create = CreateDialog {
                        open: true,
                        ..self.settings.creation()
                    };
                }
                if ui.button("Done").clicked() {
                    self.create.open = false;
                }
            });
            return;
        }

        let previous_format = self.create.format;
        ui.add_enabled_ui(!running, |ui| {
            let old = (self.create.method, self.create.level);
            self.create.show_compression(ui);
            if previous_format != self.create.format
                || old != (self.create.method, self.create.level)
            {
                self.create.status = CreateStatus::Configuring;
            }
            if self.create.format != previous_format {
                self.update_create_extension();
            }

            ui.horizontal(|ui| {
                ui.label("Save as:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.create.output)
                            .desired_width(370.0)
                            .hint_text("Choose the archive file to create"),
                    )
                    .changed()
                {
                    self.create.custom_output = !self.create.output.trim().is_empty();
                    self.create.status = CreateStatus::Configuring;
                }
                if ui.button("Browse...").clicked() {
                    self.browse_create_output();
                    self.create.status = CreateStatus::Configuring;
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(format!("Sources ({})", self.create.sources.len()));
                if ui.button("Add Files…").clicked() {
                    self.add_create_files();
                }
                if ui.button("Add Folder…").clicked() {
                    self.add_create_folder();
                }
                if !self.create.sources.is_empty() && ui.button("Clear").clicked() {
                    self.create.sources.clear();
                    self.refresh_create_output();
                }
            });
            egui::ScrollArea::vertical()
                .max_height(84.0)
                .show(ui, |ui| {
                    let mut remove = None;
                    for (index, source) in self.create.sources.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.small_button("Remove").clicked() {
                                remove = Some(index);
                            }
                            let path = source.display().to_string();
                            ui.add(egui::Label::new(&path).truncate())
                                .on_hover_text(path);
                        });
                    }
                    if let Some(index) = remove {
                        self.create.sources.remove(index);
                        self.refresh_create_output();
                    }
                });
        });
        ui.separator();
        if running {
            let progress = &self.create.progress;
            ui.add(
                egui::ProgressBar::new(progress.fraction())
                    .show_percentage()
                    .animate(running),
            );

            let current_file = if progress.current_file.is_empty() {
                "—"
            } else {
                progress.current_file.as_str()
            };
            ui.add(
                egui::Label::new(RichText::new(format!("Current file: {current_file}")).size(12.0))
                    .truncate(),
            );
            ui.label(
                RichText::new(format!(
                    "Compressed {} of {} files — {} folder(s) — {} of {}",
                    progress.processed_files,
                    progress.total_files,
                    progress.directories_added,
                    format_bytes(progress.bytes_written),
                    format_bytes(progress.total_bytes)
                ))
                .size(12.0)
                .color(METADATA_TEXT_COLOR),
            );
        }
        let error = self.create.output_error();
        if running
            || matches!(
                self.create.status,
                CreateStatus::Failed(_) | CreateStatus::Cancelled
            )
        {
            self.show_create_status(ui);
        } else if self.create.sources.is_empty() {
            ui.weak("Add a file or folder to begin.");
        } else if let Some(reason) = &error {
            ui.colored_label(Color32::LIGHT_RED, reason);
        }
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 28.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if running {
                    if ui
                        .add_enabled(!self.create.cancelling, egui::Button::new("Cancel"))
                        .clicked()
                    {
                        if let Some(job) = &self.create.job {
                            job.cancel();
                        }
                        self.create.cancelling = true;
                    }
                } else {
                    let can_start = !self.create.sources.is_empty()
                        && error.is_none()
                        && self.pending_load.is_none();
                    let mut button = egui::Button::new("Compress");
                    if can_start {
                        button = button.fill(Color32::from_rgb(0, 105, 180));
                    }
                    if ui.add_enabled(can_start, button).clicked() {
                        self.start_creation();
                    }
                    if ui.button("Close").clicked() {
                        self.create.open = false;
                    }
                }
            },
        );
    }

    fn show_create_status(&self, ui: &mut egui::Ui) {
        match &self.create.status {
            CreateStatus::Cancelled => {
                ui.label("Compression cancelled. You can change the settings or retry.");
            }
            CreateStatus::Configuring => {
                ui.label(
                    RichText::new("Choose sources, a format and a destination.")
                        .size(12.0)
                        .color(Color32::GRAY),
                );
            }
            CreateStatus::Running => {
                let text = if self.create.cancelling {
                    "Cancelling..."
                } else {
                    "Compressing..."
                };
                ui.label(
                    RichText::new(text)
                        .size(12.0)
                        .color(Color32::from_rgb(110, 180, 230)),
                );
            }
            CreateStatus::Completed(summary) => {
                let color = if summary.files_added > 0 {
                    Color32::from_rgb(110, 190, 135)
                } else {
                    Color32::GRAY
                };
                ui.label(
                    RichText::new(create_summary_message(summary))
                        .size(12.0)
                        .color(color),
                );

                if !summary.warnings.is_empty() {
                    egui::CollapsingHeader::new(format!("Warnings ({})", summary.warnings.len()))
                        .default_open(false)
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(100.0)
                                .show(ui, |ui| {
                                    for warning in &summary.warnings {
                                        ui.label(
                                            RichText::new(warning)
                                                .size(11.0)
                                                .color(METADATA_TEXT_COLOR),
                                        );
                                    }
                                });
                        });
                }
            }
            CreateStatus::Failed(message) => {
                ui.label(
                    RichText::new(message)
                        .size(12.0)
                        .color(Color32::from_rgb(230, 120, 120)),
                );
            }
        }
    }

    fn show_test_dialog(&mut self, ctx: &egui::Context) {
        if !self.test.open {
            return;
        }

        let mut open = true;
        egui::Window::new("Test Archive")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .open(&mut open)
            .show(ctx, |ui| {
                self.show_test_dialog_contents(ui);
            });

        // Keep the dialog visible while a test runs so Cancel stays reachable.
        self.test.open = self.test.open && (open || self.test.is_running());
    }

    fn show_test_dialog_contents(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(500.0);
        let running = self.test.is_running();

        ui.label(
            RichText::new(
                "Verifies that every compressed file can be read and, for ZIP and RAR archives, checks available integrity data. Nothing is extracted to disk.",
            )
            .size(12.0)
            .color(Color32::GRAY),
        );

        ui.separator();

        {
            let progress = &self.test.progress;
            ui.add(
                egui::ProgressBar::new(progress.fraction())
                    .show_percentage()
                    .animate(running),
            );

            let current_file = if progress.current_file.is_empty() {
                "—"
            } else {
                progress.current_file.as_str()
            };
            ui.add(
                egui::Label::new(RichText::new(format!("Current file: {current_file}")).size(12.0))
                    .truncate(),
            );
            ui.label(
                RichText::new(format!(
                    "Checked {} of {} files — {} folder(s) skipped — {} of {}",
                    progress.files_checked,
                    progress.total_files,
                    progress.directories_skipped,
                    format_bytes(progress.bytes_processed),
                    format_bytes(progress.total_bytes)
                ))
                .size(12.0)
                .color(METADATA_TEXT_COLOR),
            );

            ui.add_space(4.0);
        }
        self.show_test_status(ui);

        ui.separator();
        ui.horizontal(|ui| {
            let can_start =
                !running && !self.extraction.is_running() && self.pending_load.is_none();
            if ui
                .add_enabled(can_start, egui::Button::new("Start"))
                .clicked()
            {
                self.start_archive_test();
            }

            let can_cancel = running && !self.test.cancelling;
            if ui
                .add_enabled(can_cancel, egui::Button::new("Cancel"))
                .clicked()
            {
                if let Some(job) = &self.test.job {
                    job.cancel();
                }
                self.test.cancelling = true;
            }

            if ui
                .add_enabled(!running, egui::Button::new("Close"))
                .clicked()
            {
                self.test.open = false;
                self.test.cancelling = false;
                self.test.status = TestStatus::Configuring;
                self.test.progress = TestProgress::default();
            }
        });
    }

    fn show_test_status(&self, ui: &mut egui::Ui) {
        match &self.test.status {
            TestStatus::Configuring => {
                ui.label(
                    RichText::new("Ready to test archive integrity.")
                        .size(12.0)
                        .color(Color32::GRAY),
                );
            }
            TestStatus::Running => {
                let text = if self.test.cancelling {
                    "Cancelling..."
                } else {
                    "Testing..."
                };
                ui.label(
                    RichText::new(text)
                        .size(12.0)
                        .color(Color32::from_rgb(110, 180, 230)),
                );
            }
            TestStatus::Completed(summary) => {
                let color = if summary.cancelled {
                    Color32::from_rgb(220, 170, 90)
                } else if summary.files_checked > 0 {
                    Color32::from_rgb(110, 190, 135)
                } else {
                    Color32::GRAY
                };
                ui.label(
                    RichText::new(test_summary_message(summary))
                        .size(12.0)
                        .color(color),
                );
            }
            TestStatus::Failed(message) => {
                ui.label(
                    RichText::new(message)
                        .size(12.0)
                        .color(Color32::from_rgb(230, 120, 120)),
                );
            }
        }
    }

    fn show_extraction_dialog(&mut self, ctx: &egui::Context) {
        if !self.extraction.open {
            return;
        }

        let mut open = true;
        let title = if self.extraction.decrypt_mode {
            "Decrypt File"
        } else {
            "Extract Archive"
        };
        egui::Window::new(title)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .open(&mut open)
            .show(ctx, |ui| {
                self.show_extraction_dialog_contents(ui);
            });

        // A running extraction keeps the dialog visible even if the user
        // dismisses the window, so its progress and cancel control stay reachable.
        // The dialog's own Close button clears `open` from inside the contents.
        self.extraction.open = self.extraction.open && (open || self.extraction.is_running());
    }

    fn show_extraction_dialog_contents(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(540.0);
        if let Some(name) = self.archive_path.as_ref().and_then(|p| p.file_name()) {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Extracting from {}", name.to_string_lossy())).strong(),
                )
                .truncate(),
            );
            ui.small("To switch archives, close this dialog and choose Open Archive.");
            ui.separator();
        }
        let running = self.extraction.is_running();

        ui.add_enabled_ui(!running, |ui| {
            ui.horizontal(|ui| {
                ui.label("Save files to");
                ui.add(
                    egui::TextEdit::singleline(&mut self.extraction.destination)
                        .desired_width(370.0)
                        .hint_text("Choose a destination folder"),
                );
                if ui.button("Choose Folder…").clicked() {
                    let mut dialog =
                        rfd::FileDialog::new().set_title("Choose where to save extracted files");
                    let current = PathBuf::from(self.extraction.destination.trim());
                    if current.is_dir() {
                        dialog = dialog.set_directory(&current);
                    }
                    if let Some(path) = dialog.pick_folder() {
                        self.extraction.destination = path.display().to_string();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label("Extract:");
                ui.radio_value(
                    &mut self.extraction.scope,
                    ExtractionScope::All,
                    "All entries",
                );
                let selected_available = !self.selected_names.is_empty();
                ui.add_enabled_ui(selected_available, |ui| {
                    ui.radio_value(
                        &mut self.extraction.scope,
                        ExtractionScope::Selected,
                        format!("Selected entries ({})", self.selected_names.len()),
                    );
                });
            });

            if let Some(archive) = &self.archive_path {
                let folder_name = archive_folder_name(archive);
                ui.checkbox(
                    &mut self.extraction.extract_into_folder,
                    format!("Extract into folder ({folder_name}/)"),
                );
                if self.extraction.extract_into_folder
                    && !self.extraction.destination.trim().is_empty()
                {
                    let resolved = resolved_extraction_destination(
                        archive,
                        Path::new(self.extraction.destination.trim()),
                        true,
                    );
                    ui.label(
                        RichText::new(format!("Target: {}", resolved.display()))
                            .size(11.0)
                            .color(METADATA_TEXT_COLOR),
                    );
                }
            }
            ui.checkbox(
                &mut self.extraction.overwrite_existing,
                "Overwrite existing files",
            );

            let has_encrypted = self.entries.iter().any(|entry| entry.encrypted);
            if self.extraction.decrypt_mode || has_encrypted {
                ui.horizontal(|ui| {
                    ui.label("Password:");
                    password_field(
                        ui,
                        &mut self.extraction.password,
                        if self.extraction.decrypt_mode {
                            "Required"
                        } else {
                            "Optional"
                        },
                    );
                });
            }
        });

        if self.extraction.scope == ExtractionScope::Selected && self.selected_names.is_empty() {
            ui.label(
                RichText::new("Select one or more entries in the archive list.")
                    .size(12.0)
                    .color(Color32::from_rgb(220, 170, 90)),
            );
        }
        ui.label(
            RichText::new(
                "Selecting a folder includes its nested files and folders. Existing files are never overwritten. Encrypted entries are decrypted when a password is provided.",
            )
            .size(11.0)
            .color(Color32::GRAY),
        );

        ui.separator();

        let progress = &self.extraction.progress;
        {
            let fraction = if progress.total_files > 0 {
                (progress.processed_files as f32 / progress.total_files as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.add(
                egui::ProgressBar::new(fraction)
                    .show_percentage()
                    .animate(running),
            );

            let current_file = if progress.current_file.is_empty() {
                "—"
            } else {
                progress.current_file.as_str()
            };
            ui.add(
                egui::Label::new(RichText::new(format!("Current file: {current_file}")).size(12.0))
                    .truncate(),
            );
            ui.label(
                RichText::new(format!(
                    "Saved {} of {} files — {} processed — {} of {}",
                    progress.extracted_files,
                    progress.total_files,
                    progress.processed_files,
                    format_bytes(progress.bytes_written),
                    format_bytes(progress.total_bytes)
                ))
                .size(12.0)
                .color(METADATA_TEXT_COLOR),
            );

            ui.add_space(4.0);
        }
        self.show_extraction_status(ui);

        ui.separator();
        ui.horizontal(|ui| {
            let can_start = !running
                && !self.test.is_running()
                && !self.extraction.destination.trim().is_empty()
                && (!self.extraction.decrypt_mode || !self.extraction.password.is_empty())
                && (self.extraction.scope == ExtractionScope::All
                    || !self.selected_names.is_empty());
            let action_label = if self.extraction.decrypt_mode {
                "Decrypt"
            } else {
                "Extract"
            };
            if ui
                .add_enabled(can_start, egui::Button::new(action_label))
                .clicked()
            {
                self.start_extraction();
            }

            let can_cancel = running && !self.extraction.cancelling;
            if ui
                .add_enabled(can_cancel, egui::Button::new("Cancel"))
                .clicked()
            {
                if let Some(job) = &self.extraction.job {
                    job.cancel();
                }
                self.extraction.cancelling = true;
            }

            if ui
                .add_enabled(!running, egui::Button::new("Close"))
                .clicked()
            {
                self.extraction.open = false;
                self.extraction.decrypt_mode = false;
                self.extraction.password = zeroize::Zeroizing::new(String::new());
                self.extraction.cancelling = false;
                self.extraction.status = ExtractionStatus::Configuring;
                self.extraction.progress = ExtractionProgress::default();
            }
        });
    }

    fn show_extraction_status(&self, ui: &mut egui::Ui) {
        match &self.extraction.status {
            ExtractionStatus::Configuring => {
                ui.label(
                    RichText::new("Ready to extract.")
                        .size(12.0)
                        .color(Color32::GRAY),
                );
            }
            ExtractionStatus::Running => {
                let text = if self.extraction.cancelling {
                    "Cancelling..."
                } else {
                    "Extracting..."
                };
                ui.label(
                    RichText::new(text)
                        .size(12.0)
                        .color(Color32::from_rgb(110, 180, 230)),
                );
            }
            ExtractionStatus::Completed(summary) => {
                let color = if summary.cancelled {
                    Color32::from_rgb(220, 170, 90)
                } else if summary.files_extracted > 0 {
                    Color32::from_rgb(110, 190, 135)
                } else {
                    Color32::GRAY
                };
                ui.label(
                    RichText::new(extraction_summary_message(summary))
                        .size(12.0)
                        .color(color),
                );

                if !summary.warnings.is_empty() {
                    egui::CollapsingHeader::new(format!("Warnings ({})", summary.warnings.len()))
                        .default_open(false)
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(120.0)
                                .show(ui, |ui| {
                                    for warning in &summary.warnings {
                                        ui.label(
                                            RichText::new(warning)
                                                .size(11.0)
                                                .color(METADATA_TEXT_COLOR),
                                        );
                                    }
                                });
                        });
                }
            }
            ExtractionStatus::Failed(message) => {
                ui.label(
                    RichText::new(message)
                        .size(12.0)
                        .color(Color32::from_rgb(230, 120, 120)),
                );
            }
        }
    }

    fn show_archive_info(&mut self) {
        let Some(path) = self.archive_path.as_ref() else {
            self.status = "Open an archive first.".to_owned();
            return;
        };

        let file_count = self.entries.iter().filter(|entry| !entry.is_dir).count();
        let folder_count = self.entries.len() - file_count;
        let total_size: u64 = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.size)
            .sum();
        let compressed_size: u64 = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.compressed_size)
            .sum();

        self.status = format!(
            "{} — {file_count} files, {folder_count} folders, {} total ({} compressed)",
            path.display(),
            format_bytes(total_size),
            format_bytes(compressed_size)
        );
    }

    fn visible_listing(&self) -> (Vec<ArchiveEntry>, Vec<usize>) {
        let entries = if self.search.trim().is_empty() {
            entries_at_level(&self.entries, &self.browsing.current_dir_prefix())
        } else {
            search_entries(&self.entries, &self.search)
        };
        let visible = visible_entry_indices(&entries, "", self.show_hidden_system_files);
        (entries, visible)
    }

    fn select_all_visible(&mut self) {
        let (entries, visible) = self.visible_listing();
        let names: Vec<_> = visible
            .into_iter()
            .map(|i| entries[i].name.clone())
            .collect();

        self.selection_anchor = names.first().cloned();
        let count = names.len();
        self.selected_names = names.into_iter().collect();
        self.status = format!(
            "{count} entr{} selected",
            if count == 1 { "y" } else { "ies" }
        );
    }

    fn show_menu_bar(&mut self, ui: &mut egui::Ui) {
        let has_archive = self.archive_path.is_some();
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New Archive...").clicked() {
                    ui.close();
                    self.open_create_dialog();
                }
                if ui.button("Open Archive...").clicked() {
                    ui.close();
                    self.open_archive();
                }
                ui.separator();
                if ui
                    .add_enabled(has_archive, egui::Button::new("Close Archive"))
                    .clicked()
                {
                    ui.close();
                    self.close_archive();
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui
                    .add_enabled(has_archive, egui::Button::new("Select All"))
                    .clicked()
                {
                    ui.close();
                    self.select_all_visible();
                }
            });
            ui.menu_button("View", |ui| {
                if ui
                    .add_enabled(
                        has_archive && self.pending_load.is_none(),
                        egui::Button::new("Refresh Listing"),
                    )
                    .clicked()
                {
                    ui.close();
                    self.refresh_archive();
                }
                ui.separator();
                if ui
                    .checkbox(
                        &mut self.show_hidden_system_files,
                        "Show Hidden/System Files",
                    )
                    .changed()
                {
                    #[cfg(target_os = "macos")]
                    unsafe {
                        mac::cp_hidden(self.show_hidden_system_files);
                    }
                    ui.close();
                }
            });
            ui.menu_button("Archive", |ui| {
                if ui
                    .add_enabled(has_archive, egui::Button::new("Extract"))
                    .on_disabled_hover_text("Open an archive first.")
                    .clicked()
                {
                    ui.close();
                    self.open_extraction_dialog();
                }
                if ui
                    .add_enabled(has_archive, egui::Button::new("Test Archive"))
                    .on_disabled_hover_text("Open an archive first.")
                    .clicked()
                {
                    ui.close();
                    self.open_test_dialog();
                }
                if ui
                    .add_enabled(has_archive, egui::Button::new("Archive Information"))
                    .on_disabled_hover_text("Open an archive first.")
                    .clicked()
                {
                    ui.close();
                    self.show_archive_info();
                }
            });
            ui.menu_button("Help", |ui| {
                ui.label(concat!("CraftPack ", env!("CARGO_PKG_VERSION"), " Preview"));
                ui.label("Rust archive manager");
            });
        });
    }

    fn show_address_bar(&mut self, ui: &mut egui::Ui) {
        let nav_size = egui::vec2(28.0, 27.0);
        let has_archive = self.archive_path.is_some();

        ui.horizontal(|ui| {
            let back_enabled = has_archive && !self.browsing.back_history.is_empty();
            if ui
                .add_enabled(back_enabled, egui::Button::new("←").min_size(nav_size))
                .on_hover_text("Back")
                .clicked()
            {
                self.browsing.go_back();
            }
            let forward_enabled = has_archive && !self.browsing.forward_history.is_empty();
            if ui
                .add_enabled(forward_enabled, egui::Button::new("→").min_size(nav_size))
                .on_hover_text("Forward")
                .clicked()
            {
                self.browsing.go_forward();
            }
            let up_enabled = has_archive && !self.browsing.current_dir_prefix().is_empty();
            if ui
                .add_enabled(up_enabled, egui::Button::new("↑").min_size(nav_size))
                .on_hover_text("Up one level")
                .clicked()
            {
                self.browsing.go_up();
            }
            ui.separator();

            // Lay the search field out from the right first, then let the path
            // label occupy all remaining space to the left of it. The label is
            // explicitly left-aligned so the path starts directly after the
            // navigation controls.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let search_width = (ui.available_width() - 200.0).clamp(120.0, 210.0);
                ui.add_sized(
                    [search_width, 27.0],
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search archive...")
                        .align(egui::Align2::LEFT_TOP),
                );

                let path_width = ui.available_width().max(0.0);
                let (path, color) = match self.archive_path.as_ref() {
                    Some(archive) => {
                        let filename = archive
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("Archive");
                        let current = self.browsing.current_dir_prefix();
                        let breadcrumb = if current.is_empty() {
                            filename.to_owned()
                        } else {
                            format!("{filename} / {}", current.replace('/', " / "))
                        };
                        (breadcrumb, PATH_TEXT_COLOR)
                    }
                    None => ("No archive opened".to_owned(), Color32::GRAY),
                };
                let (path_rect, _) =
                    ui.allocate_exact_size(egui::vec2(path_width, 27.0), egui::Sense::hover());
                let mut path_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(path_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                path_ui.add(
                    egui::Label::new(RichText::new(path).color(color))
                        .truncate()
                        .selectable(false),
                );
            });
        });
    }

    fn show_file_header(&self, ui: &mut egui::Ui) {
        let gap = ui.spacing().item_spacing.x;
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
        let content_rect = rect.shrink2(egui::vec2(ROW_HORIZONTAL_PADDING, 0.0));
        let widths = column_widths(content_rect.width(), gap);
        let mut header_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        header_ui.spacing_mut().item_spacing.x = gap;

        column_label(
            &mut header_ui,
            widths[0],
            22.0,
            RichText::new("Name").strong(),
            egui::Align::Min,
        );
        column_label(
            &mut header_ui,
            widths[1],
            22.0,
            RichText::new("Size").strong(),
            egui::Align::Max,
        );
        column_label(
            &mut header_ui,
            widths[2],
            22.0,
            RichText::new("Type").strong(),
            egui::Align::Min,
        );
        column_label(
            &mut header_ui,
            widths[3],
            22.0,
            RichText::new("Compressed").strong(),
            egui::Align::Max,
        );
        ui.separator();
    }

    fn show_file_list(&mut self, ui: &mut egui::Ui) {
        if self.archive_path.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(((ui.available_height() - 204.0) * 0.42).max(0.0));
                if self.pending_load.is_some() {
                    ui.spinner();
                    ui.label("Opening archive…");
                    return;
                }
                let logo = self.logo.get_or_insert_with(|| {
                    let icon = app_icon();
                    let size = [icon.width as usize, icon.height as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
                    ui.ctx()
                        .load_texture("CraftPack logo", image, egui::TextureOptions::LINEAR)
                });
                ui.image((logo.id(), egui::vec2(96.0, 96.0)));
                ui.heading("CraftPack");
                ui.add_space(6.0);
                ui.label("Create an archive or open one to browse, test and extract files.");
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let button = egui::vec2(126.0, 34.0);
                    let gap = ui.spacing().item_spacing.x;
                    ui.add_space((ui.available_width() - 2.0 * button.x - gap) / 2.0);
                    if ui
                        .add_sized(
                            button,
                            egui::Button::new("New archive").fill(Color32::from_rgb(0, 105, 180)),
                        )
                        .clicked()
                    {
                        self.open_create_dialog();
                    }
                    if ui
                        .add_sized(button, egui::Button::new("Open archive"))
                        .clicked()
                    {
                        self.open_archive();
                    }
                });
            });
            return;
        }
        self.show_file_header(ui);

        let searching = !self.search.trim().is_empty();
        let (level_entries, visible_indices) = self.visible_listing();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if visible_indices.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("No matching entries").color(Color32::GRAY));
                    return;
                }

                ui.spacing_mut().item_spacing.y = 2.0;
                let modifiers = ui.input(|input| input.modifiers);
                let mut clicked_index = None;
                let mut open_directory = None;
                let mut open_decrypt = false;
                let mut open_extract_selected = false;

                for &entry_index in &visible_indices {
                    let entry = &level_entries[entry_index];
                    let selected = self.selected_names.contains(entry.name.as_str());
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(
                            ui.available_width(),
                            match self.settings.compact {
                                1 => ROW_HEIGHT - 4.,
                                2 => ROW_HEIGHT + 6.,
                                _ => ROW_HEIGHT,
                            },
                        ),
                        egui::Sense::click(),
                    );

                    if selected {
                        ui.painter().rect_filled(rect, 2.0, SELECTED_ROW_FILL);
                    } else if response.contains_pointer() {
                        ui.painter().rect_filled(rect, 2.0, HOVERED_ROW_FILL);
                    }

                    let content_rect = rect.shrink2(egui::vec2(ROW_HORIZONTAL_PADDING, 0.0));
                    let widths = column_widths(content_rect.width(), ui.spacing().item_spacing.x);
                    let mut row_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(content_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    row_ui.spacing_mut().item_spacing.x = ui.spacing().item_spacing.x;

                    let icon = if entry.is_dir { "📁" } else { "📄" };
                    let lock = if entry.encrypted { " 🔒" } else { "" };
                    let display_name = format!("{icon}  {}{lock}", entry.name);
                    let name_color = if selected {
                        Color32::from_rgb(235, 239, 244)
                    } else {
                        Color32::from_rgb(210, 212, 216)
                    };
                    let kind = if entry.is_dir { "Folder" } else { "File" };

                    column_label(
                        &mut row_ui,
                        widths[0],
                        rect.height(),
                        RichText::new(display_name).color(name_color),
                        egui::Align::Min,
                    );
                    column_label(
                        &mut row_ui,
                        widths[1],
                        rect.height(),
                        RichText::new(format_bytes(entry.size)).color(METADATA_TEXT_COLOR),
                        egui::Align::Max,
                    );
                    column_label(
                        &mut row_ui,
                        widths[2],
                        rect.height(),
                        RichText::new(kind).color(METADATA_TEXT_COLOR),
                        egui::Align::Min,
                    );
                    column_label(
                        &mut row_ui,
                        widths[3],
                        rect.height(),
                        RichText::new(format_bytes(entry.compressed_size))
                            .color(METADATA_TEXT_COLOR),
                        egui::Align::Max,
                    );

                    if response.double_clicked() {
                        if entry.is_dir {
                            // Entry names are already full archive-relative paths.
                            open_directory = Some(normalize_entry_path(&entry.name));
                        } else if searching {
                            // Reveal a search result in its parent directory.
                            open_directory = Some(entry_directory(&entry.name));
                        }
                    } else if response.clicked() {
                        clicked_index = Some(entry_index);
                    } else if response.secondary_clicked() && !selected {
                        self.selected_names.clear();
                        self.selected_names.insert(entry.name.clone());
                        self.selection_anchor = Some(entry.name.clone());
                    }

                    let can_decrypt = matches!(
                        self.archive_format,
                        Some(ArchiveFormat::Zip | ArchiveFormat::SevenZ | ArchiveFormat::Rar)
                    );
                    let decrypt_label = if entry.encrypted {
                        "Decrypt..."
                    } else {
                        "Decrypt with Password..."
                    };
                    response.context_menu(|ui| {
                        if entry.is_dir {
                            if ui.button("Open Folder").clicked() {
                                open_directory = Some(normalize_entry_path(&entry.name));
                                ui.close();
                            }
                        } else if searching && ui.button("Reveal in Folder").clicked() {
                            open_directory = Some(entry_directory(&entry.name));
                            ui.close();
                        }
                        if ui
                            .add_enabled(can_decrypt, egui::Button::new(decrypt_label))
                            .clicked()
                        {
                            open_decrypt = true;
                            ui.close();
                        }
                        if ui.button("Extract Selected...").clicked() {
                            open_extract_selected = true;
                            ui.close();
                        }
                    });
                }

                if let Some(entry_index) = clicked_index {
                    apply_selection_click(
                        &mut self.selected_names,
                        &mut self.selection_anchor,
                        &level_entries,
                        &visible_indices,
                        entry_index,
                        modifiers,
                    );
                }

                if open_decrypt {
                    self.open_decrypt_dialog();
                } else if open_extract_selected {
                    self.open_extraction_dialog();
                }

                if let Some(directory) = open_directory {
                    let target = if directory.is_empty() {
                        String::new()
                    } else {
                        format!("{directory}/")
                    };
                    self.browsing.navigate_to(target);
                    if searching {
                        self.search.clear();
                    }
                }
            });
    }

    fn show_status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let dot = if self.archive_path.is_some() {
                Color32::from_rgb(65, 170, 115)
            } else {
                Color32::from_rgb(130, 130, 130)
            };
            ui.label(RichText::new("●").color(dot).size(11.0));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let format = self
                    .archive_format
                    .map(|format| format.label())
                    .unwrap_or("—");
                ui.label(
                    RichText::new(format!("Format: {format}"))
                        .size(11.0)
                        .color(Color32::GRAY),
                );

                let status_width = ui.available_width().max(0.0);
                ui.add_sized(
                    [status_width, 18.0],
                    egui::Label::new(RichText::new(&self.status).size(11.0).color(Color32::GRAY))
                        .truncate()
                        .halign(egui::Align::LEFT),
                );
            });
        });
    }
}

fn column_label(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: impl Into<egui::WidgetText>,
    align: egui::Align,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let layout = if align == egui::Align::Max {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    let mut column_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    column_ui.add(egui::Label::new(text).truncate().selectable(false));
}

fn column_widths(available_width: f32, gap: f32) -> [f32; 4] {
    let fixed = SIZE_COLUMN_WIDTH + TYPE_COLUMN_WIDTH + COMPRESSED_COLUMN_WIDTH + gap * 3.0;
    let name_width = (available_width - fixed).max(120.0);
    [
        name_width,
        SIZE_COLUMN_WIDTH,
        TYPE_COLUMN_WIDTH,
        COMPRESSED_COLUMN_WIDTH,
    ]
}

fn apply_selection_click(
    selected: &mut HashSet<String>,
    anchor: &mut Option<String>,
    entries: &[ArchiveEntry],
    visible_indices: &[usize],
    clicked_index: usize,
    modifiers: egui::Modifiers,
) {
    let Some(clicked_entry) = entries.get(clicked_index) else {
        return;
    };
    let clicked_name = clicked_entry.name.as_str();
    let additive = modifiers.command || modifiers.ctrl;

    if modifiers.shift {
        let anchor_position = anchor.as_deref().and_then(|anchor_name| {
            visible_indices
                .iter()
                .position(|&index| entries[index].name == anchor_name)
        });
        let clicked_position = visible_indices
            .iter()
            .position(|&index| index == clicked_index);

        if let (Some(anchor_position), Some(clicked_position)) = (anchor_position, clicked_position)
        {
            let (start, end) = if anchor_position <= clicked_position {
                (anchor_position, clicked_position)
            } else {
                (clicked_position, anchor_position)
            };

            if !additive {
                selected.clear();
            }
            for &index in &visible_indices[start..=end] {
                selected.insert(entries[index].name.clone());
            }
            return;
        }

        // The anchor may have been filtered out of the current view. In that
        // case fall back to a normal selection rather than selecting an
        // unexpected range.
        if !additive {
            selected.clear();
        }
        selected.insert(clicked_name.to_owned());
        *anchor = Some(clicked_name.to_owned());
    } else if additive {
        if !selected.remove(clicked_name) {
            selected.insert(clicked_name.to_owned());
        }
        *anchor = Some(clicked_name.to_owned());
    } else {
        selected.clear();
        selected.insert(clicked_name.to_owned());
        *anchor = Some(clicked_name.to_owned());
    }
}

fn retain_existing_selections(
    selected: &mut HashSet<String>,
    anchor: &mut Option<String>,
    entries: &[ArchiveEntry],
) {
    let entry_names: HashSet<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    selected.retain(|name| entry_names.contains(name.as_str()));

    if anchor
        .as_deref()
        .is_some_and(|name| !entry_names.contains(name))
    {
        *anchor = None;
    }
}

/// Expand selected inferred directories into their descendant entries.
///
/// Inferred directories are synthetic entries that do not exist in the archive,
/// so the extraction engine cannot match them by name. Selecting one should
/// still extract its recursive contents, so add every descendant entry name.
fn expand_selection_for_extraction(
    selected: &HashSet<String>,
    entries: &[ArchiveEntry],
) -> HashSet<String> {
    let mut expanded = selected.clone();

    for name in selected {
        let is_archive_entry = entries.iter().any(|entry| entry.name == *name);
        if is_archive_entry || !name.ends_with('/') {
            continue;
        }

        let prefix = normalize_entry_path(name);
        if prefix.is_empty() {
            continue;
        }

        for entry in entries {
            let path = normalize_entry_path(&entry.name);
            if path == prefix || path.starts_with(&format!("{prefix}/")) {
                expanded.insert(entry.name.clone());
            }
        }
    }

    expanded
}

fn is_system_metadata_entry(name: &str) -> bool {
    let normalized = name.replace('\\', "/");
    let mut last_component = "";

    for component in normalized
        .split('/')
        .filter(|component| !component.is_empty())
    {
        if component.eq_ignore_ascii_case("__MACOSX") {
            return true;
        }
        last_component = component;
    }

    if last_component.is_empty() {
        return false;
    }

    last_component.eq_ignore_ascii_case(".DS_Store")
        || last_component.eq_ignore_ascii_case("Thumbs.db")
        || last_component.eq_ignore_ascii_case("desktop.ini")
        || last_component.starts_with("._")
}

fn visible_entry_indices(
    entries: &[ArchiveEntry],
    search: &str,
    show_hidden_system_files: bool,
) -> Vec<usize> {
    let query = search.trim().to_lowercase();

    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            (show_hidden_system_files || !is_system_metadata_entry(&entry.name))
                && (query.is_empty() || entry.name.to_lowercase().contains(&query))
        })
        .map(|(index, _)| index)
        .collect()
}

// Computing browsing state helpers ////////////////////////////////////////////

/// Normalize an archive entry name into a logical path without leading or
/// trailing slashes. ZIP names use '/', but tolerate '\' as well.
fn normalize_entry_path(name: &str) -> String {
    name.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// Returns the directory that directly contains this entry.
///
/// Directory entries end with '/', so their containing directory is the
/// logical path with the final component removed. For example:
///   "Music/"                    -> ""
///   "Music/Climber Playlist/"   -> "Music"
///   "Music/song.mp3"            -> "Music"
///   "song.mp3"                  -> ""
fn entry_directory(name: &str) -> String {
    let normalized = normalize_entry_path(name);
    match normalized.rfind('/') {
        Some(index) => normalized[..index].to_owned(),
        None => String::new(),
    }
}

/// Returns true if the entry lives at the archive root.
#[allow(dead_code)]
fn is_root_entry(name: &str) -> bool {
    entry_directory(name).is_empty()
}

/// If `path` is a strict descendant of `current`, return the immediate child
/// directory of `current` on the path to `path` (as a full logical path).
fn immediate_child_dir(path: &str, current: &str) -> Option<String> {
    if current.is_empty() {
        if path.is_empty() {
            return None;
        }
        path.split('/').next().map(str::to_owned)
    } else {
        let rest = path.strip_prefix(current)?.strip_prefix('/')?;
        if rest.is_empty() {
            return None;
        }
        rest.split('/')
            .next()
            .map(|child| format!("{current}/{child}"))
    }
}

/// Check whether `entry_dir` is `browsing_prefix` itself or a descendant of it.
#[allow(dead_code)]
fn is_child_of_directory(entry_dir: &str, browsing_prefix: &str) -> bool {
    if browsing_prefix.is_empty() {
        return true;
    }
    entry_dir == browsing_prefix || entry_dir.starts_with(&format!("{browsing_prefix}/"))
}

/// Infer every directory that is implied by an archive entry path.
/// Explicit directory entries and file paths both contribute, and the result
/// is deduplicated. Returns full logical paths, e.g. "Music",
/// "Music/Climber Playlist".
#[allow(dead_code)]
fn infer_missing_directories(entries: &[ArchiveEntry]) -> Vec<String> {
    let mut directories = Vec::new();
    let mut seen = HashSet::new();

    for entry in entries {
        let path = normalize_entry_path(&entry.name);
        let mut parts: Vec<&str> = path.split('/').collect();
        if !entry.is_dir {
            // Drop the file name; only its parent directories are inferred.
            parts.pop();
        }

        let mut prefix = String::new();
        for part in parts {
            if part.is_empty() {
                continue;
            }
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if seen.insert(prefix.clone()) {
                directories.push(prefix.clone());
            }
        }
    }

    directories
}

/// Build the entries displayed at one browsing level.
///
/// Only immediate children of `browsing_prefix` are returned. Directories that
/// are implied by nested file paths but lack an explicit directory entry are
/// added as synthetic directory entries so they can be opened. Explicit
/// directory entries always win, so inferred directories are never duplicated.
fn entries_at_level(entries: &[ArchiveEntry], browsing_prefix: &str) -> Vec<ArchiveEntry> {
    let current = browsing_prefix.trim_matches('/');

    // Every directory explicitly present in the archive, by logical path.
    let explicit_dirs: HashSet<String> = entries
        .iter()
        .filter(|entry| entry.is_dir)
        .map(|entry| normalize_entry_path(&entry.name))
        .filter(|path| !path.is_empty())
        .collect();

    let mut level = Vec::new();
    let mut inferred = Vec::new();
    let mut inferred_seen = HashSet::new();

    for entry in entries {
        let parent = entry_directory(&entry.name);
        if parent == current {
            // Immediate child of the current directory.
            level.push(entry.clone());
        } else if let Some(child) = immediate_child_dir(&parent, current)
            && !explicit_dirs.contains(&child)
            && inferred_seen.insert(child.clone())
        {
            // A nested path needs an intermediate directory at this level.
            inferred.push(child);
        }
    }

    for directory in inferred {
        level.push(ArchiveEntry {
            name: format!("{directory}/"),
            size: 0,
            compressed_size: 0,
            is_dir: true,
            encrypted: false,
        });
    }

    level
}

/// Archive-wide search. Returns matching entries with their full relative
/// paths, regardless of the directory currently being browsed.
fn search_entries(entries: &[ArchiveEntry], query: &str) -> Vec<ArchiveEntry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    entries
        .iter()
        .filter(|entry| entry.name.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

fn archive_folder_name(archive: &Path) -> String {
    let file_name = archive
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    ArchiveFormat::from_path(archive)
        .and_then(|format| {
            file_name
                .strip_suffix(&format!(".{}", format.extension()))
                .map(str::to_owned)
        })
        .or_else(|| {
            archive
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Extracted".to_owned())
}

fn default_extraction_base(archive: &Path) -> PathBuf {
    archive
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn resolved_extraction_destination(archive: &Path, base: &Path, into_folder: bool) -> PathBuf {
    if !into_folder {
        return base.to_path_buf();
    }
    let folder = archive_folder_name(archive);
    if base.file_name().is_some_and(|name| name == folder.as_str()) {
        base.to_path_buf()
    } else {
        base.join(folder)
    }
}

fn create_summary_message(summary: &CreateSummary) -> String {
    let mut message = format!("Created archive with {} file(s)", summary.files_added);

    if summary.volume_count > 1 {
        message.push_str(&format!(" · {} volumes", summary.volume_count));
    }
    if summary.directories_added > 0 {
        message.push_str(&format!(", {} folder(s)", summary.directories_added));
    }
    if summary.skipped_entries > 0 {
        message.push_str(&format!(
            ", {} entr{} skipped",
            summary.skipped_entries,
            if summary.skipped_entries == 1 {
                "y"
            } else {
                "ies"
            }
        ));
    }
    message.push_str(&format!(
        " — {} input → {} archive",
        format_bytes(summary.bytes_written),
        format_bytes(summary.archive_bytes)
    ));
    if summary.bytes_written > 0 {
        let savings = 100.0 * (1.0 - summary.archive_bytes as f64 / summary.bytes_written as f64);
        if savings < 0.0 {
            message.push_str(&format!(" ({:.1}% larger)", -savings));
        } else if savings >= 99.95 && summary.archive_bytes > 0 {
            message.push_str(" (>99.9% saved)");
        } else {
            message.push_str(&format!(" ({savings:.1}% saved)"));
        }
    }

    message
}

fn extraction_summary_message(summary: &ExtractionSummary) -> String {
    let mut message = if summary.cancelled {
        format!(
            "Extraction cancelled — {} file(s) extracted",
            summary.files_extracted
        )
    } else {
        format!("Extracted {} file(s)", summary.files_extracted)
    };

    if summary.directories_created > 0 {
        message.push_str(&format!(
            ", {} folder(s) created",
            summary.directories_created
        ));
    }
    if summary.skipped_entries > 0 {
        message.push_str(&format!(
            ", {} entr{} skipped",
            summary.skipped_entries,
            if summary.skipped_entries == 1 {
                "y"
            } else {
                "ies"
            }
        ));
    }
    if summary.bytes_written > 0 {
        message.push_str(&format!(" — {}", format_bytes(summary.bytes_written)));
    }
    message
}

fn test_summary_message(summary: &TestSummary) -> String {
    let mut message = if summary.cancelled {
        format!(
            "Test cancelled — {} of {} file(s) checked ({} of {})",
            summary.files_checked,
            summary.total_files,
            format_bytes(summary.bytes_checked),
            format_bytes(summary.total_bytes)
        )
    } else {
        format!(
            "Archive OK — {} file(s) verified ({})",
            summary.files_checked,
            format_bytes(summary.bytes_checked)
        )
    };

    if summary.directories_skipped > 0 {
        message.push_str(&format!(
            ", {} folder(s) skipped",
            summary.directories_skipped
        ));
    }
    message
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.2} MB", value / MB)
    } else if value >= KB {
        format!("{:.2} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

impl eframe::App for CraftPackApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_load(ui.ctx());
        self.poll_extraction(ui.ctx());
        self.poll_archive_test(ui.ctx());
        self.poll_creation(ui.ctx());

        // Keep worker-owned staging guards alive until normal close cleanup
        // finishes. Never block the UI thread waiting on a subprocess.
        let busy = self.create.is_running()
            || self.extraction.is_running()
            || self.test.is_running()
            || self.pending_load.is_some();
        #[cfg(target_os = "macos")]
        self.handle_menu(ui.ctx(), busy);
        if busy && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if self.closing {
            if !busy {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            if let Some(job) = &self.create.job {
                job.cancel();
            }
            if let Some(job) = &self.extraction.job {
                job.cancel();
            }
            if let Some(job) = &self.test.job {
                job.cancel();
            }
            if let Some(job) = &self.pending_load {
                job.cancel.store(true, Ordering::Relaxed);
            }
            ui.spinner();
            ui.label("Stopping archive operations…");
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            return;
        }

        let dropped_paths: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped_paths.is_empty() {
            if !busy
                && self.unlock.unlock.is_none()
                && !self.create.open
                && self.settings.compress_drop(&dropped_paths)
            {
                self.open_create_dialog();
            }
            if self.create.open && !self.create.is_running() {
                for path in dropped_paths {
                    if !self.create.sources.contains(&path) {
                        self.create.sources.push(path);
                    }
                }
                self.refresh_create_output();
            } else if !self.create.open
                && !busy
                && self.unlock.unlock.is_none()
                && let Some(path) = dropped_paths.into_iter().next()
                && path.is_file()
            {
                self.begin_load(path);
            }
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if self.create.open || self.unlock.unlock.is_some() {
                ui.disable();
            }
            self.show_menu_bar(ui);
            ui.separator();
            if !self.settings.hide_toolbar || self.pending_load.is_some() {
                self.show_toolbar(ui);
                ui.separator();
            }
            if self.archive_path.is_some() {
                self.show_address_bar(ui);
                ui.separator();
            }
            let size = egui::vec2(
                ui.available_width(),
                (ui.available_height() - 44.0).max(0.0),
            );
            ui.allocate_ui(size, |ui| {
                ui.set_min_height(size.y);
                self.show_file_list(ui);
            });
            ui.separator();
            self.show_status_bar(ui);
        });

        if self.unlock.unlock.is_none() {
            self.show_extraction_dialog(ui.ctx());
            self.show_test_dialog(ui.ctx());
            self.show_create_dialog(ui.ctx());
        }
        self.show_unlock_dialog(ui.ctx());
    }
}

impl CraftPackApp {
    fn show_unlock_dialog(&mut self, ctx: &egui::Context) {
        if self.unlock.unlock.is_none() {
            return;
        }
        egui::Window::new("Unlock Archive")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    "Enter the archive password. It stays in memory until you close the archive.",
                );
                if !self.unlock.message.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.unlock.message);
                }
                let field = password_field(ui, &mut self.unlock.secret, "Password");
                ui.horizontal(|ui| {
                    let has_password = !self.unlock.secret.is_empty();
                    let submit = ui
                        .add_enabled(has_password, egui::Button::new("Unlock"))
                        .clicked();
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if has_password
                        && (submit || enter)
                        && let Some(path) = self.unlock.unlock.take()
                    {
                        let password = Arc::new(std::mem::take(&mut self.unlock.secret));
                        self.begin_load_with_password(path, password);
                    }
                    if ui.button("Cancel").clicked() {
                        self.unlock.unlock = None;
                        self.unlock.secret = Default::default();
                        self.status = "Opening cancelled.".into();
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_app_icon_has_expected_size_and_alpha() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        assert_eq!(icon.rgba[3], 0);
        assert!(icon.rgba[(128 * 256 + 128) * 4 + 3] >= 250);
    }

    #[test]
    fn creation_names_follow_sources_until_edited() {
        let mut app = CraftPackApp::empty();
        app.create.sources = vec!["inputs/one.txt".into(), "inputs/two.txt".into()];
        app.refresh_create_output();
        assert_eq!(Path::new(&app.create.output), Path::new("inputs/one.zip"));
        app.create.sources.remove(0);
        app.refresh_create_output();
        assert_eq!(Path::new(&app.create.output), Path::new("inputs/two.zip"));
        app.create.sources.clear();
        app.refresh_create_output();
        assert!(app.create.output.is_empty());
        app.create.output = "custom.TAR.GZ".into();
        app.create.custom_output = true;
        app.refresh_create_output();
        assert_eq!(app.create.output, "custom.TAR.GZ");
        app.update_create_extension();
        assert_eq!(app.create.output, "custom.zip");
    }

    #[test]
    fn creation_blocks_false_extensions_and_resets_after_success() {
        let mut app = CraftPackApp::empty();
        for name in ["sample.7z", "sample.tar.gz", "sample", ""] {
            app.create.output = name.into();
            assert!(app.create.output_error().is_some());
        }
        app.create.output = "sample.ZIP".into();
        assert!(app.create.output_error().is_none());
        app.create.status = CreateStatus::Completed(CreateSummary::default());
        app.open_create_dialog();
        assert!(app.create.output.is_empty());
    }

    #[test]
    fn resolved_extraction_destination_creates_archive_folder() {
        let archive = Path::new("/tmp/downloads/bundle.tar.gz");
        let base = Path::new("/tmp/downloads");
        assert_eq!(
            resolved_extraction_destination(archive, base, true),
            PathBuf::from("/tmp/downloads/bundle")
        );
        assert_eq!(
            resolved_extraction_destination(archive, Path::new("/tmp/downloads/bundle"), true),
            PathBuf::from("/tmp/downloads/bundle")
        );
        assert_eq!(
            resolved_extraction_destination(archive, base, false),
            PathBuf::from("/tmp/downloads")
        );
    }

    #[test]
    fn select_all_respects_folder_search_and_hidden_filter() {
        let mut app = CraftPackApp::empty();
        app.entries = entries();
        app.entries[0].name = "sub/alpha.txt".into();
        app.entries[1].name = "sub/.DS_Store".into();
        app.browsing.navigate_to("sub/".into());
        app.select_all_visible();
        assert_eq!(app.selected_names, HashSet::from(["sub/alpha.txt".into()]));
        app.search = "charlie".into();
        app.select_all_visible();
        assert_eq!(app.selected_names, HashSet::from(["charlie.txt".into()]));
    }

    #[test]
    fn creation_summary_handles_savings_growth_and_empty_input() {
        let mut summary = CreateSummary {
            archive_bytes: 50,
            ..Default::default()
        };
        assert!(!create_summary_message(&summary).contains('%'));
        summary.bytes_written = 100;
        assert!(create_summary_message(&summary).contains("50.0% saved"));
        summary.bytes_written = 25;
        assert!(create_summary_message(&summary).contains("100.0% larger"));
    }

    fn entries() -> Vec<ArchiveEntry> {
        ["alpha.txt", "bravo.txt", "charlie.txt", "delta.txt"]
            .into_iter()
            .map(|name| ArchiveEntry {
                name: name.to_owned(),
                size: 10,
                compressed_size: 5,
                is_dir: false,
                encrypted: false,
            })
            .collect()
    }

    fn named_entries(names: &[&str]) -> Vec<ArchiveEntry> {
        names
            .iter()
            .map(|name| ArchiveEntry {
                name: (*name).to_owned(),
                size: 1,
                compressed_size: 1,
                is_dir: (*name).ends_with('/'),
                encrypted: false,
            })
            .collect()
    }

    #[test]
    fn system_metadata_entries_are_detected() {
        for name in [
            "__MACOSX/",
            "__MACOSX/foo/._bar",
            ".DS_Store",
            "folder/.DS_Store",
            "._song.mp3",
            "folder/._song.mp3",
            "Thumbs.db",
            "folder/thumbs.db",
            "desktop.ini",
            "folder/Desktop.ini",
            "folder\\Thumbs.db",
        ] {
            assert!(is_system_metadata_entry(name), "{name} should be hidden");
        }
    }

    #[test]
    fn legitimate_configuration_entries_remain_visible() {
        for name in [
            ".env",
            ".gitignore",
            "package.json",
            "Cargo.toml",
            "config.yaml",
            "README.md",
            "src/main.rs",
            "docs/.env.example",
            "folder/Cargo.toml",
            ".github/workflows/ci.yml",
        ] {
            assert!(
                !is_system_metadata_entry(name),
                "{name} should remain visible"
            );
        }
    }

    #[test]
    fn visible_entry_indices_hide_and_reveal_system_entries() {
        let entries = named_entries(&[
            ".DS_Store",
            "src/main.rs",
            "__MACOSX/",
            "Cargo.toml",
            "._main.rs",
        ]);

        assert_eq!(visible_entry_indices(&entries, "", false), vec![1, 3]);
        assert_eq!(
            visible_entry_indices(&entries, "", true),
            vec![0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn filtered_visible_indices_preserve_original_entries() {
        let entries = named_entries(&["__MACOSX/", "._song.mp3", "song.mp3"]);
        let visible = visible_entry_indices(&entries, "", false);

        assert_eq!(visible, vec![2]);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "__MACOSX/");
        assert_eq!(entries[1].name, "._song.mp3");
        assert_eq!(entries[visible[0]].name, "song.mp3");
    }

    #[test]
    fn search_respects_hidden_system_file_filter() {
        let entries = named_entries(&[".DS_Store", "src/.DS_Store", "src/main.rs", "README.md"]);

        assert!(visible_entry_indices(&entries, "ds_store", false).is_empty());
        assert_eq!(
            visible_entry_indices(&entries, "ds_store", true),
            vec![0, 1]
        );
        assert_eq!(visible_entry_indices(&entries, "main", false), vec![2]);
    }

    fn command_click() -> egui::Modifiers {
        egui::Modifiers {
            command: true,
            ..Default::default()
        }
    }

    fn shift_click() -> egui::Modifiers {
        egui::Modifiers {
            shift: true,
            ..Default::default()
        }
    }

    #[test]
    fn single_click_replaces_selection() {
        let entries = entries();
        let visible = [0, 1, 2, 3];
        let mut selected = HashSet::from(["alpha.txt".to_owned()]);
        let mut anchor = Some("alpha.txt".to_owned());

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            2,
            egui::Modifiers::default(),
        );

        assert_eq!(selected, HashSet::from(["charlie.txt".to_owned()]));
        assert_eq!(anchor.as_deref(), Some("charlie.txt"));
    }

    #[test]
    fn command_click_toggles_selection() {
        let entries = entries();
        let visible = [0, 1, 2, 3];
        let mut selected = HashSet::new();
        let mut anchor = None;

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            1,
            command_click(),
        );
        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            2,
            command_click(),
        );

        assert_eq!(
            selected,
            HashSet::from(["bravo.txt".to_owned(), "charlie.txt".to_owned()])
        );

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            1,
            command_click(),
        );

        assert_eq!(selected, HashSet::from(["charlie.txt".to_owned()]));
    }

    #[test]
    fn shift_click_selects_visible_range() {
        let entries = entries();
        let visible = [0, 1, 2, 3];
        let mut selected = HashSet::new();
        let mut anchor = None;

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            1,
            egui::Modifiers::default(),
        );
        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            3,
            shift_click(),
        );

        assert_eq!(
            selected,
            HashSet::from([
                "bravo.txt".to_owned(),
                "charlie.txt".to_owned(),
                "delta.txt".to_owned(),
            ])
        );
    }

    #[test]
    fn shift_click_uses_filtered_visible_range() {
        let entries = entries();
        let visible = [1, 3];
        let mut selected = HashSet::from(["bravo.txt".to_owned()]);
        let mut anchor = Some("bravo.txt".to_owned());

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            3,
            shift_click(),
        );

        assert_eq!(
            selected,
            HashSet::from(["bravo.txt".to_owned(), "delta.txt".to_owned()])
        );
    }

    #[test]
    fn hidden_anchor_falls_back_to_single_selection() {
        let entries = entries();
        let visible = [2, 3];
        let mut selected = HashSet::from(["bravo.txt".to_owned()]);
        let mut anchor = Some("bravo.txt".to_owned());

        apply_selection_click(
            &mut selected,
            &mut anchor,
            &entries,
            &visible,
            3,
            shift_click(),
        );

        assert_eq!(selected, HashSet::from(["delta.txt".to_owned()]));
        assert_eq!(anchor.as_deref(), Some("delta.txt"));
    }

    #[test]
    fn retained_selection_drops_missing_entries() {
        let entries = entries();
        let mut selected = HashSet::from(["alpha.txt".to_owned(), "missing.txt".to_owned()]);
        let mut anchor = Some("missing.txt".to_owned());

        retain_existing_selections(&mut selected, &mut anchor, &entries);

        assert_eq!(selected, HashSet::from(["alpha.txt".to_owned()]));
        assert_eq!(anchor, None);
    }

    fn level_names(entries: &[ArchiveEntry], browsing_prefix: &str) -> Vec<String> {
        entries_at_level(entries, browsing_prefix)
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    #[test]
    fn directory_entries_belong_to_their_parent_directory() {
        assert_eq!(entry_directory("Music/"), "");
        assert_eq!(entry_directory("Music/Climber Playlist/"), "Music");
        assert_eq!(entry_directory("Music/song.mp3"), "Music");
        assert_eq!(entry_directory("song.mp3"), "");
        assert_eq!(entry_directory("Music\\song.mp3"), "Music");
        assert!(is_root_entry("Music/"));
        assert!(is_root_entry("song.mp3"));
        assert!(!is_root_entry("Music/song.mp3"));
    }

    #[test]
    fn root_listing_with_explicit_directories() {
        let entries = named_entries(&[
            "Music/",
            "Music/song.mp3",
            "Documents/",
            "Documents/README.md",
        ]);

        assert_eq!(level_names(&entries, ""), vec!["Music/", "Documents/"]);
    }

    #[test]
    fn root_listing_infers_directories_from_file_paths() {
        let entries = named_entries(&[
            "Music/song.mp3",
            "Music/Banjara collection/song.mp3",
            "Documents/README.md",
        ]);

        let level = entries_at_level(&entries, "");
        let names: Vec<&str> = level.iter().map(|entry| entry.name.as_str()).collect();

        assert_eq!(names, vec!["Music/", "Documents/"]);
        assert!(level.iter().all(|entry| entry.is_dir));
    }

    #[test]
    fn root_listing_mixes_root_files_and_nested_directories() {
        let entries = named_entries(&["README.md", "Music/song.mp3", "notes.txt"]);

        assert_eq!(
            level_names(&entries, ""),
            vec!["README.md", "notes.txt", "Music/"]
        );
    }

    #[test]
    fn empty_archive_has_empty_root() {
        let entries: Vec<ArchiveEntry> = Vec::new();

        assert!(entries_at_level(&entries, "").is_empty());
    }

    #[test]
    fn explicit_directory_wins_over_inferred_directory() {
        let entries = named_entries(&["Music/", "Music/song.mp3"]);

        let level = entries_at_level(&entries, "");

        assert_eq!(level.len(), 1);
        assert_eq!(level[0].name, "Music/");
    }

    #[test]
    fn inferred_directories_are_not_duplicated() {
        let entries = named_entries(&["Music/a.mp3", "Music/b.mp3", "Music/Sub/c.mp3"]);

        let root = entries_at_level(&entries, "");
        assert_eq!(
            root.iter().filter(|entry| entry.name == "Music/").count(),
            1
        );

        let inside = entries_at_level(&entries, "Music");
        let names: Vec<&str> = inside.iter().map(|entry| entry.name.as_str()).collect();

        assert_eq!(names, vec!["Music/a.mp3", "Music/b.mp3", "Music/Sub/"]);
        assert_eq!(
            names.iter().filter(|name| **name == "Music/Sub/").count(),
            1
        );
    }

    #[test]
    fn nested_level_shows_only_immediate_children() {
        let entries = named_entries(&[
            "Music/",
            "Music/Banjara collection/",
            "Music/Climber Playlist/",
            "Music/song.mp3",
            "Music/Banjara collection/song1.mp3",
            "Music/Climber Playlist/song3.mp3",
        ]);

        assert_eq!(
            level_names(&entries, "Music"),
            vec![
                "Music/Banjara collection/",
                "Music/Climber Playlist/",
                "Music/song.mp3",
            ]
        );
    }

    #[test]
    fn nested_level_infers_missing_directories() {
        let entries = named_entries(&[
            "Music/Banjara collection/song1.mp3",
            "Music/Banjara collection/song2.mp3",
            "Music/Climber Playlist/song3.mp3",
        ]);

        assert_eq!(
            level_names(&entries, "Music"),
            vec!["Music/Banjara collection/", "Music/Climber Playlist/"]
        );
    }

    #[test]
    fn multi_level_navigation_reaches_deep_entries() {
        let entries = named_entries(&[
            "Music/Banjara collection/song1.mp3",
            "Music/Banjara collection/Albums/album1.mp3",
        ]);

        assert_eq!(level_names(&entries, ""), vec!["Music/"]);
        assert_eq!(
            level_names(&entries, "Music"),
            vec!["Music/Banjara collection/"]
        );
        assert_eq!(
            level_names(&entries, "Music/Banjara collection"),
            vec![
                "Music/Banjara collection/song1.mp3",
                "Music/Banjara collection/Albums/",
            ]
        );
    }

    #[test]
    fn metadata_filtering_applies_at_root_and_inside_folders() {
        let entries = named_entries(&[
            ".DS_Store",
            "Music/",
            "Music/.DS_Store",
            "Music/song.mp3",
            "Documents/",
        ]);

        let root = entries_at_level(&entries, "");
        let root_visible = visible_entry_indices(&root, "", false);
        let root_names: Vec<&str> = root_visible
            .iter()
            .map(|&index| root[index].name.as_str())
            .collect();
        assert_eq!(root_names, vec!["Music/", "Documents/"]);

        let inside = entries_at_level(&entries, "Music");
        let inside_visible = visible_entry_indices(&inside, "", false);
        let inside_names: Vec<&str> = inside_visible
            .iter()
            .map(|&index| inside[index].name.as_str())
            .collect();
        assert_eq!(inside_names, vec!["Music/song.mp3"]);

        let inside_all = visible_entry_indices(&inside, "", true);
        assert_eq!(inside_all.len(), 2);
    }

    #[test]
    fn search_is_archive_wide_with_full_paths() {
        let entries = named_entries(&[
            "Music/Climber Playlist/song3.mp3",
            "Music/Banjara collection/song1.mp3",
            "Documents/README.md",
        ]);

        let results = search_entries(&entries, "song");
        let names: Vec<&str> = results.iter().map(|entry| entry.name.as_str()).collect();

        assert_eq!(
            names,
            vec![
                "Music/Climber Playlist/song3.mp3",
                "Music/Banjara collection/song1.mp3",
            ]
        );
        assert!(names.iter().all(|name| name.contains('/')));
    }

    #[test]
    fn search_result_parent_navigation_targets_parent_directory() {
        let entries = named_entries(&["Music/Climber Playlist/song3.mp3"]);

        let results = search_entries(&entries, "song3");
        let parent = entry_directory(&results[0].name);
        assert_eq!(parent, "Music/Climber Playlist");

        let mut browsing = BrowsingState::new();
        browsing.navigate_to(format!("{parent}/"));
        assert_eq!(browsing.current_dir_prefix(), "Music/Climber Playlist");

        assert_eq!(
            level_names(&entries, &browsing.current_dir_prefix()),
            vec!["Music/Climber Playlist/song3.mp3"]
        );
    }

    #[test]
    fn back_returns_to_root_after_first_navigation() {
        let mut browsing = BrowsingState::new();

        browsing.navigate_to("Music/".to_owned());
        assert!(browsing.go_back());
        assert_eq!(browsing.current_dir_prefix(), "");
    }

    #[test]
    fn back_forward_and_up_navigation_work_consistently() {
        let mut browsing = BrowsingState::new();

        browsing.navigate_to("Music/".to_owned());
        browsing.navigate_to("Music/Climber Playlist/".to_owned());
        assert_eq!(browsing.current_dir_prefix(), "Music/Climber Playlist");

        assert!(browsing.go_up());
        assert_eq!(browsing.current_dir_prefix(), "Music");

        assert!(browsing.go_back());
        assert_eq!(browsing.current_dir_prefix(), "Music/Climber Playlist");

        assert!(browsing.go_forward());
        assert_eq!(browsing.current_dir_prefix(), "Music");

        assert!(browsing.go_up());
        assert_eq!(browsing.current_dir_prefix(), "");

        assert!(!browsing.go_up());
    }

    #[test]
    fn opening_second_archive_resets_browsing_state() {
        let mut browsing = BrowsingState::new();
        browsing.navigate_to("Music/".to_owned());
        browsing.navigate_to("Music/Climber Playlist/".to_owned());
        assert_eq!(browsing.current_dir_prefix(), "Music/Climber Playlist");

        // `finish_load` replaces the state with `BrowsingState::new()`.
        let reset = BrowsingState::new();
        assert_eq!(reset.current_dir_prefix(), "");
        assert!(reset.back_history.is_empty());
        assert!(reset.forward_history.is_empty());
    }

    #[test]
    fn selection_is_preserved_when_navigating_between_levels() {
        let entries = named_entries(&["Music/", "Music/song.mp3", "Documents/"]);
        let mut selected = HashSet::new();
        let mut anchor = None;

        let root = entries_at_level(&entries, "");
        let root_visible = visible_entry_indices(&root, "", false);
        let music_index = root
            .iter()
            .position(|entry| entry.name == "Music/")
            .unwrap();
        apply_selection_click(
            &mut selected,
            &mut anchor,
            &root,
            &root_visible,
            music_index,
            egui::Modifiers::default(),
        );
        assert_eq!(selected, HashSet::from(["Music/".to_owned()]));

        // Navigating to another level does not discard the selection.
        let inside = entries_at_level(&entries, "Music");
        assert!(selected.contains("Music/"));
        assert_eq!(
            inside
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Music/song.mp3"]
        );

        let inside_visible = visible_entry_indices(&inside, "", false);
        apply_selection_click(
            &mut selected,
            &mut anchor,
            &inside,
            &inside_visible,
            0,
            egui::Modifiers::default(),
        );
        assert_eq!(selected, HashSet::from(["Music/song.mp3".to_owned()]));
    }

    #[test]
    fn reported_music_archive_shows_root_directory() {
        let entries = named_entries(&[
            "Music/",
            "Music/Banjara collection/",
            "Music/Climber Playlist/",
            "Music/Hindi Old songs/",
            "Music/Banjara collection/song1.mp3",
            "Music/Climber Playlist/song3.mp3",
            "Music/Hindi Old songs/song4.mp3",
        ]);

        // Regression: this archive previously rendered "No matching entries".
        assert_eq!(level_names(&entries, ""), vec!["Music/"]);
    }

    #[test]
    fn inferred_directory_selection_expands_to_descendants_for_extraction() {
        let entries = named_entries(&[
            "Music/Climber Playlist/song1.mp3",
            "Music/Climber Playlist/Albums/album1.mp3",
            "Music/Other/song.mp3",
        ]);
        let selected = HashSet::from(["Music/Climber Playlist/".to_owned()]);

        let expanded = expand_selection_for_extraction(&selected, &entries);

        assert!(expanded.contains("Music/Climber Playlist/song1.mp3"));
        assert!(expanded.contains("Music/Climber Playlist/Albums/album1.mp3"));
        assert!(!expanded.contains("Music/Other/song.mp3"));
    }
}
