use super::*;

#[derive(Default)]
pub struct Settings {
    pub drop_action: usize,
    pub prompt: bool,
    pub compact: usize,
    pub hide_toolbar: bool,
    pub format: CreateFormat,
    pub method: ZipMethod,
    pub preset: Option<usize>,
    pub save_to: Option<PathBuf>,
    pub extract_to: Option<PathBuf>,
    pub parent: bool,
    pub exclude: bool,
    pub verify: bool,
    pub require_key: bool,
    pub no_folder: bool,
    pub limits: ExtractionLimits,
    pub reveal_create: bool,
    pub reveal_extract: bool,
}

impl Settings {
    pub fn creation(&self) -> CreateDialog {
        let mut dialog = CreateDialog {
            format: self.format,
            method: self.method,
            require_key: self.require_key,
            ..Default::default()
        };
        dialog.level = dialog.compression().presets()[self.preset.unwrap_or(1)];
        dialog
    }
    pub fn extraction(&self, path: &Path) -> ExtractionDialog {
        ExtractionDialog {
            extract_into_folder: !self.no_folder,
            destination: self
                .extract_to
                .clone()
                .unwrap_or_else(|| default_extraction_base(path))
                .display()
                .to_string(),
            ..Default::default()
        }
    }
    pub fn compress_drop(&self, paths: &[PathBuf]) -> bool {
        match self.drop_action {
            1 => false,
            2 => true,
            _ => paths.len() != 1 || paths[0].is_dir() || ArchiveFormat::detect(&paths[0]).is_err(),
        }
    }
}

#[cfg(target_os = "macos")]
pub mod mac {
    use super::*;
    use std::{
        ffi::{CStr, CString, OsStr},
        os::unix::ffi::OsStrExt,
        sync::{Mutex, OnceLock},
    };
    static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
    static EVENTS: Mutex<Vec<(i32, Option<PathBuf>)>> = Mutex::new(Vec::new());

    unsafe extern "C" {
        pub fn cp_prepare();
        fn cp_install();
        pub fn cp_show();
        fn cp_read(key: *const i8) -> i32;
        fn cp_folder() -> *const i8;
        pub fn cp_hidden(shown: bool);
        fn cp_finish(path: *const i8, reveal: bool, folder: bool);
    }
    // Copy AppKit's borrowed filesystem representation before leaving the callback.
    fn path(ptr: *const i8) -> Option<PathBuf> {
        (!ptr.is_null())
            .then(|| PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(ptr) }.to_bytes())))
    }
    #[unsafe(no_mangle)]
    extern "C" fn cp_event(action: i32, file: *const i8) {
        if let Ok(mut events) = EVENTS.lock() {
            events.push((action, path(file)));
        }
        if let Some(ctx) = CONTEXT.get() {
            ctx.request_repaint();
        }
    }
    pub fn finished(file: &Path, reveal: bool, folder: bool) {
        if let Ok(p) = CString::new(file.as_os_str().as_bytes()) {
            unsafe { cp_finish(p.as_ptr(), reveal, folder) }
        }
    }
    fn read(key: &CStr) -> usize {
        unsafe { cp_read(key.as_ptr()).max(0) as usize }
    }
    fn location(key: &CStr) -> Option<PathBuf> {
        match read(key) {
            n @ (1 | 2) => {
                std::env::home_dir().map(|p| p.join(if n == 1 { "Downloads" } else { "Desktop" }))
            }
            3 => path(unsafe { cp_folder() }),
            _ => None,
        }
    }
    impl CraftPackApp {
        pub fn install_menu(&mut self, ctx: &egui::Context) {
            let _ = CONTEXT.set(ctx.clone());
            unsafe { cp_install() };
            self.apply_settings(ctx);
        }
        fn apply_settings(&mut self, ctx: &egui::Context) {
            let settings = Settings {
                drop_action: read(c"Drop"),
                prompt: read(c"PromptExtract") != 0,
                compact: read(c"Rows"),
                hide_toolbar: read(c"Toolbar") == 0,
                format: CreateFormat::ALL
                    .get(read(c"Format"))
                    .copied()
                    .unwrap_or_default(),
                method: ZipMethod::ALL
                    .get(read(c"Method"))
                    .copied()
                    .unwrap_or_default(),
                preset: Some(read(c"Level").min(2)),
                save_to: location(c"SaveTo"),
                extract_to: location(c"ExtractTo"),
                parent: read(c"Parent") != 0,
                exclude: read(c"Exclude") != 0,
                verify: read(c"Verify") != 0,
                require_key: read(c"RequireKey") != 0,
                no_folder: read(c"Subfolder") == 0,
                limits: ExtractionLimits {
                    max_file_bytes: (4u64 << 30) >> read(c"FileLimit").min(3),
                    max_total_bytes: (16u64 << 30) >> read(c"TotalLimit").min(2),
                    max_entries: [100000, 50000, 10000][read(c"Entries").min(2)],
                    overwrite_existing: false,
                },
                reveal_create: read(c"RevealCreate") != 0,
                reveal_extract: read(c"RevealExtract") != 0,
            };
            ctx.set_zoom_factor([1., 1.1, 1.2][read(c"Zoom").min(2)]);
            self.show_hidden_system_files = read(c"Hidden") != 0;
            if !self.extraction.open
                && !self.extraction.is_running()
                && let Some(p) = &self.archive_path
                && (self.settings.extract_to != settings.extract_to
                    || self.settings.no_folder != settings.no_folder)
            {
                self.extraction = settings.extraction(p);
            }
            self.settings = settings;
        }
        pub fn handle_menu(&mut self, ctx: &egui::Context, busy: bool) {
            let events = std::mem::take(&mut *EVENTS.lock().unwrap());
            for (action, file) in events {
                match action {
                    0 => self.apply_settings(ctx),
                    1 => {
                        self.unlock.password = Default::default();
                        self.unlock.secret = Default::default();
                        self.extraction.password = Default::default();
                        self.create.secret = Default::default();
                        self.create.confirm = Default::default();
                        self.status = "Password fields cleared.".into();
                    }
                    _ if busy
                        || self.pending_load.is_some()
                        || self.unlock.unlock.is_some()
                        || self.create.open =>
                    {
                        self.status =
                            "Finish the current action before opening another archive.".into();
                    }
                    2 => self.open_archive(),
                    3 => self.open_create_dialog(),
                    4 => self.open_extraction_dialog(),
                    5 => self.open_test_dialog(),
                    6 => self.show_archive_info(),
                    7 => self.refresh_archive(),
                    8 => {
                        if let Some(p) = file {
                            self.begin_load(p);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
#[cfg(not(target_os = "macos"))]
pub mod mac {
    pub fn finished(_: &std::path::Path, _: bool, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_archive_resets_the_old_destination_password_and_overwrite() {
        let mut app = CraftPackApp::empty();
        app.finish_load("one/a.rar".into(), vec![]);
        app.extraction.destination = "custom".into();
        app.extraction.overwrite_existing = true;
        app.extraction.password.push_str("example");
        app.finish_load("two/b.rar".into(), vec![]);
        assert_eq!(app.extraction.destination, "two");
        assert!(app.extraction.password.is_empty());
        assert!(!app.extraction.overwrite_existing);
        assert!(app.extraction.extract_into_folder);
    }

    #[test]
    fn settings_control_new_archives_and_extraction_defaults() {
        let mut app = CraftPackApp::empty();
        app.settings = Settings {
            format: CreateFormat::SevenZ,
            preset: Some(0),
            save_to: Some("output".into()),
            parent: true,
            require_key: true,
            extract_to: Some("extracted".into()),
            no_folder: true,
            ..Default::default()
        };
        app.open_create_dialog();
        app.create.sources = vec!["inputs/a".into(), "inputs/b".into()];
        app.refresh_create_output();
        assert_eq!(Path::new(&app.create.output), Path::new("output/inputs.7z"));
        assert_eq!(app.create.level, app.create.compression().presets()[0]);
        assert!(app.create.output_error().unwrap().contains("password"));
        let extract = app.settings.extraction(Path::new("other/archive.rar"));
        assert_eq!(extract.destination, "extracted");
        assert!(!extract.extract_into_folder);
    }

    #[test]
    fn automatic_drop_recognizes_archives_and_ordinary_files() {
        let settings = Settings::default();
        assert!(!settings.compress_drop(&["tests/rar/sample.rar".into()]));
        assert!(settings.compress_drop(&["Cargo.toml".into()]));
        assert!(settings.compress_drop(&["src".into()]));
        assert!(settings.compress_drop(&["tests/rar/sample.rar".into(), "Cargo.toml".into()]));
    }
}
