use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const COPY_BUFFER_SIZE: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const MAX_WARNINGS: usize = 200;

#[derive(Default)]
pub struct CreateOptions {
    pub exclude_metadata: bool,
    pub verify: bool,
    pub password: crate::archive::ArchivePassword,
}

/// Container written by the compression feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreateFormat {
    #[default]
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
}

impl CreateFormat {
    pub const ALL: [CreateFormat; 7] = [
        CreateFormat::Zip,
        CreateFormat::SevenZ,
        CreateFormat::Tar,
        CreateFormat::TarGz,
        CreateFormat::TarBz2,
        CreateFormat::TarXz,
        CreateFormat::TarZst,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z",
            Self::Tar => "TAR (uncompressed)",
            Self::TarGz => "TAR.GZ (gzip)",
            Self::TarBz2 => "TAR.BZ2 (bzip2)",
            Self::TarXz => "TAR.XZ (xz)",
            Self::TarZst => "TAR.ZST (zstd)",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarBz2 => "tar.bz2",
            Self::TarXz => "tar.xz",
            Self::TarZst => "tar.zst",
        }
    }

    #[cfg(test)]
    pub fn is_supported_extension(extension: &str) -> bool {
        Self::ALL
            .iter()
            .any(|format| format.extension() == extension)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZipMethod {
    Store,
    #[default]
    Deflate,
    Bzip2,
    Zstd,
}

impl ZipMethod {
    pub const ALL: [Self; 4] = [Self::Store, Self::Deflate, Self::Bzip2, Self::Zstd];

    pub fn label(self) -> &'static str {
        match self {
            Self::Store => "Store",
            Self::Deflate => "Deflate",
            Self::Bzip2 => "Bzip2",
            Self::Zstd => "Zstandard",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Compression {
    SevenZ(i32),
    ZipStore,
    ZipDeflate(i32),
    ZipBzip2(i32),
    ZipZstd(i32),
    Tar,
    Gzip(i32),
    Bzip2(i32),
    Xz(i32),
    Zstd(i32),
}

impl Compression {
    pub fn new(format: CreateFormat, method: ZipMethod, level: i32) -> Self {
        match format {
            CreateFormat::SevenZ => Self::SevenZ(level),
            CreateFormat::Zip => match method {
                ZipMethod::Store => Self::ZipStore,
                ZipMethod::Deflate => Self::ZipDeflate(level),
                ZipMethod::Bzip2 => Self::ZipBzip2(level),
                ZipMethod::Zstd => Self::ZipZstd(level),
            },
            CreateFormat::Tar => Self::Tar,
            CreateFormat::TarGz => Self::Gzip(level),
            CreateFormat::TarBz2 => Self::Bzip2(level),
            CreateFormat::TarXz => Self::Xz(level),
            CreateFormat::TarZst => Self::Zstd(level),
        }
    }

    pub fn levels(self) -> Option<(i32, std::ops::RangeInclusive<i32>)> {
        match self {
            Self::SevenZ(n) => Some((n, 0..=9)),
            Self::ZipStore | Self::Tar => None,
            Self::ZipZstd(n) | Self::Zstd(n) => Some((n, -7..=22)),
            Self::Xz(n) => Some((n, 0..=9)),
            Self::ZipDeflate(n) | Self::ZipBzip2(n) | Self::Gzip(n) | Self::Bzip2(n) => {
                Some((n, 1..=9))
            }
        }
    }

    pub fn presets(self) -> [i32; 3] {
        match self {
            Self::ZipZstd(_) | Self::Zstd(_) => [1, 3, 19],
            Self::SevenZ(_) => [1, 5, 9],
            Self::Xz(_) => [0, 6, 9],
            _ => [1, 6, 9],
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CreateProgress {
    pub current_file: String,
    pub processed_files: usize,
    pub total_files: usize,
    pub bytes_written: u64,
    pub total_bytes: u64,
    pub directories_added: usize,
}

impl CreateProgress {
    pub fn fraction(&self) -> f32 {
        if self.total_bytes > 0 {
            (self.bytes_written as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
        } else if self.total_files > 0 {
            (self.processed_files as f32 / self.total_files as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CreateSummary {
    pub first_volume: Option<PathBuf>,
    pub volume_count: usize,
    pub archive_bytes: u64,
    pub files_added: usize,
    pub directories_added: usize,
    pub skipped_entries: usize,
    pub warnings: Vec<String>,
    pub bytes_written: u64,
}

#[derive(Debug, Clone)]
pub enum CreateEvent {
    Started {
        total_files: usize,
        total_bytes: u64,
    },
    Progress(CreateProgress),
    Finished(CreateSummary),
    Failed(String),
}

#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error("Archive creation was cancelled.")]
    Cancelled,
    #[error("Choose at least one file or folder to compress.")]
    NoSources,
    #[error("An archive already exists at {0}")]
    DestinationExists(String),
    #[error("Could not create the archive: {0}")]
    Archive(String),
    #[error("Could not {action} {path}: {source}")]
    IoContext {
        action: String,
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
}

pub struct CreateHandle {
    receiver: Receiver<CreateEvent>,
    cancel: Arc<AtomicBool>,
}

impl CreateHandle {
    pub fn try_recv(&self) -> Result<CreateEvent, TryRecvError> {
        self.receiver.try_recv()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Starts archive creation on a worker thread.
pub fn spawn_create(
    output: PathBuf,
    compression: Compression,
    sources: Vec<PathBuf>,
    options: CreateOptions,
) -> CreateHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (sender, receiver) = mpsc::channel();

    std::thread::spawn(move || {
        let event_sender = sender.clone();
        let mut emit = move |event| {
            let _ = event_sender.send(event);
        };

        match create_with_options(
            &output,
            compression,
            &sources,
            &options,
            &worker_cancel,
            &mut emit,
        ) {
            Ok(summary) => {
                let _ = sender.send(CreateEvent::Finished(summary));
            }
            Err(error) => {
                let _ = sender.send(CreateEvent::Failed(error.to_string()));
            }
        }
    });

    CreateHandle { receiver, cancel }
}

/// Creates an archive synchronously from `sources` (files and/or folders).
/// The caller is responsible for running this off the UI thread.
#[cfg(test)]
pub fn create_archive(
    output: &Path,
    compression: Compression,
    sources: &[PathBuf],
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    create_with_options(
        output,
        compression,
        sources,
        &Default::default(),
        cancel,
        emit,
    )
}

pub fn create_with_options(
    output: &Path,
    compression: Compression,
    sources: &[PathBuf],
    options: &CreateOptions,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    if sources.is_empty() {
        return Err(CreateError::NoSources);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(CreateError::Cancelled);
    }

    if let Some((level, range)) = compression.levels()
        && !range.contains(&level)
    {
        return Err(CreateError::Archive(format!(
            "Level {level} is outside {range:?}"
        )));
    }
    let mut plan = plan_sources(sources, cancel)?;
    if options.exclude_metadata {
        plan.entries
            .retain(|item| !crate::is_system_metadata_entry(&item.archive_name));
        plan.total_files = plan
            .entries
            .iter()
            .filter(|item| item.kind == PlannedKind::File)
            .count();
        plan.total_bytes = plan.entries.iter().map(|item| item.size).sum();
    }
    if plan.entries.is_empty() {
        return Err(CreateError::NoSources);
    }

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent)
            .map_err(|error| io_error("create output directory", parent, error))?;
    }

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                CreateError::DestinationExists(output.display().to_string())
            } else {
                io_error("create archive", output, error)
            }
        })?;
    let mut guard = OutputGuard::new(output.to_path_buf());

    emit(CreateEvent::Started {
        total_files: plan.total_files,
        total_bytes: plan.total_bytes,
    });

    let zip = match compression {
        Compression::ZipStore => Some((CompressionMethod::Stored, None)),
        Compression::ZipDeflate(n) => Some((CompressionMethod::Deflated, Some(n))),
        Compression::ZipBzip2(n) => Some((CompressionMethod::Bzip2, Some(n))),
        Compression::ZipZstd(n) => Some((CompressionMethod::Zstd, Some(n))),
        _ => None,
    };
    let mut summary = if let Compression::SevenZ(level) = compression {
        write_7z(file, output, &plan, level, options, cancel, emit)?
    } else if let Some((method, level)) = zip {
        write_zip(file, output, &plan, method, level, cancel, emit)?
    } else {
        write_tar(file, output, compression, &plan, cancel, emit)?
    };
    summary.archive_bytes = fs::metadata(output)
        .map_err(|e| io_error("measure archive", output, e))?
        .len();

    if options.verify {
        let result =
            crate::test_archive::test_with_password(output, &options.password, cancel, &mut |_| {})
                .map_err(|e| CreateError::Archive(format!("Verification failed: {e}")))?;
        if result.cancelled {
            return Err(CreateError::Cancelled);
        }
    }
    guard.disarm();
    Ok(summary)
}

fn write_7z(
    file: File,
    output: &Path,
    plan: &CreatePlan,
    level: i32,
    options: &CreateOptions,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
    use sevenz_rust2::{ArchiveEntry as SevenZEntry, ArchiveWriter, Password};

    let mut writer = ArchiveWriter::new(file)
        .map_err(|err| CreateError::Archive(format!("Could not initialize 7z archive: {err}")))?;
    let lzma2 = Lzma2Options::from_level(level.max(0) as u32);
    if options.password.is_empty() {
        writer.set_content_methods(vec![lzma2.into()]);
    } else {
        writer.set_content_methods(vec![
            AesEncoderOptions::new(Password::new(options.password.as_str())).into(),
            lzma2.into(),
        ]);
    }

    let mut summary = CreateSummary {
        first_volume: Some(output.to_path_buf()),
        volume_count: 1,
        skipped_entries: plan.skipped_entries,
        warnings: plan.warnings.clone(),
        ..Default::default()
    };
    let mut processed_files = 0_usize;
    let mut bytes_written = 0_u64;

    for entry in &plan.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(CreateError::Cancelled);
        }

        match entry.kind {
            PlannedKind::Directory => {
                let sz_entry = SevenZEntry::new_directory(&entry.archive_name);
                writer
                    .push_archive_entry(sz_entry, None::<&[u8]>)
                    .map_err(|err| {
                        CreateError::Archive(format!(
                            "Could not add directory '{}': {err}",
                            entry.archive_name
                        ))
                    })?;
                summary.directories_added += 1;
            }
            PlannedKind::File => {
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));

                let source_file = File::open(&entry.source)
                    .map_err(|err| io_error("read source file", &entry.source, err))?;
                let sz_entry = SevenZEntry::new_file(&entry.archive_name);
                writer
                    .push_archive_entry(sz_entry, Some(source_file))
                    .map_err(|err| {
                        CreateError::Archive(format!(
                            "Could not compress '{}': {err}",
                            entry.archive_name
                        ))
                    })?;

                processed_files += 1;
                bytes_written = bytes_written.saturating_add(entry.size);
                summary.files_added += 1;
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));
            }
        }
    }

    writer.finish().map_err(|err| {
        CreateError::Archive(format!(
            "Could not finalize 7z archive {}: {err}",
            output.display()
        ))
    })?;
    summary.bytes_written = bytes_written;
    Ok(summary)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlannedKind {
    File,
    Directory,
}

#[derive(Debug)]
struct PlannedEntry {
    source: PathBuf,
    archive_name: String,
    kind: PlannedKind,
    size: u64,
}

#[derive(Debug)]
struct CreatePlan {
    entries: Vec<PlannedEntry>,
    total_files: usize,
    total_bytes: u64,
    warnings: Vec<String>,
    skipped_entries: usize,
}

fn plan_sources(sources: &[PathBuf], cancel: &AtomicBool) -> Result<CreatePlan, CreateError> {
    let mut plan = CreatePlan {
        entries: Vec::new(),
        total_files: 0,
        total_bytes: 0,
        warnings: Vec::new(),
        skipped_entries: 0,
    };
    let mut seen = HashSet::new();

    for source in sources {
        if cancel.load(Ordering::Relaxed) {
            return Err(CreateError::Cancelled);
        }

        let metadata = fs::symlink_metadata(source)
            .map_err(|error| io_error("inspect source", source, error))?;
        let Some(file_name) = source.file_name() else {
            return Err(CreateError::Archive(format!(
                "Cannot use {} as an archive source",
                source.display()
            )));
        };
        let root_name = clean_archive_component(&file_name.to_string_lossy());
        if root_name.is_empty() {
            return Err(CreateError::Archive(format!(
                "Cannot derive an archive name for {}",
                source.display()
            )));
        }

        plan_path(source, &root_name, &metadata, &mut plan, &mut seen, cancel)?;
    }

    Ok(plan)
}

fn plan_path(
    source: &Path,
    archive_name: &str,
    metadata: &fs::Metadata,
    plan: &mut CreatePlan,
    seen: &mut HashSet<String>,
    cancel: &AtomicBool,
) -> Result<(), CreateError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CreateError::Cancelled);
    }

    let file_type = metadata.file_type();

    if file_type.is_symlink() {
        plan.skipped_entries += 1;
        push_warning(
            &mut plan.warnings,
            format!("Skipped symbolic link: {}", source.display()),
        );
        return Ok(());
    }

    if file_type.is_dir() {
        let directory_name = ensure_trailing_slash(archive_name);
        if seen.insert(directory_name.clone()) {
            plan.entries.push(PlannedEntry {
                source: source.to_path_buf(),
                archive_name: directory_name.clone(),
                kind: PlannedKind::Directory,
                size: 0,
            });
        }

        let mut children: Vec<_> = fs::read_dir(source)
            .map_err(|error| io_error("read directory", source, error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| io_error("read directory entry", source, error))?;
        children.sort_by_key(|child| child.file_name());

        for child in children {
            if cancel.load(Ordering::Relaxed) {
                return Err(CreateError::Cancelled);
            }
            let child_path = child.path();
            let child_metadata = fs::symlink_metadata(&child_path)
                .map_err(|error| io_error("inspect source", &child_path, error))?;
            let child_name = format!(
                "{}{}",
                directory_name,
                clean_archive_component(&child.file_name().to_string_lossy())
            );
            plan_path(
                &child_path,
                &child_name,
                &child_metadata,
                plan,
                seen,
                cancel,
            )?;
        }
        return Ok(());
    }

    if file_type.is_file() {
        if seen.insert(archive_name.to_owned()) {
            let size = metadata.len();
            if size > crate::extract::ExtractionLimits::default().max_file_bytes {
                push_warning(
                    &mut plan.warnings,
                    format!(
                        "{archive_name} exceeds CraftPack’s default per-file extraction limit."
                    ),
                );
            }
            plan.total_files += 1;
            plan.total_bytes = plan.total_bytes.saturating_add(size);
            plan.entries.push(PlannedEntry {
                source: source.to_path_buf(),
                archive_name: archive_name.to_owned(),
                kind: PlannedKind::File,
                size,
            });
        }
        return Ok(());
    }

    plan.skipped_entries += 1;
    push_warning(
        &mut plan.warnings,
        format!("Skipped special file: {}", source.display()),
    );
    Ok(())
}

// Reserve headroom for incompressible data and block overhead near 4 GiB.
fn needs_zip64(size: u64, stored: bool) -> bool {
    let overhead = if stored { 0 } else { size / 50 + 1024 };
    size.saturating_add(overhead) >= u64::from(u32::MAX)
}

fn write_zip(
    file: File,
    output: &Path,
    plan: &CreatePlan,
    method: CompressionMethod,
    level: Option<i32>,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(level.map(i64::from));
    let mut summary = CreateSummary {
        warnings: plan.warnings.clone(),
        skipped_entries: plan.skipped_entries,
        ..Default::default()
    };
    let mut bytes_written = 0_u64;
    let mut processed_files = 0_usize;

    for entry in &plan.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(CreateError::Cancelled);
        }

        match entry.kind {
            PlannedKind::Directory => {
                writer.add_directory(&entry.archive_name, options)?;
                summary.directories_added += 1;
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));
            }
            PlannedKind::File => {
                let mut source = File::open(&entry.source)
                    .map_err(|error| io_error("open source file", &entry.source, error))?;
                let large = needs_zip64(entry.size, method == CompressionMethod::Stored);
                writer.start_file(&entry.archive_name, options.large_file(large))?;

                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));

                let mut on_progress = |file_bytes: u64| {
                    emit(CreateEvent::Progress(CreateProgress {
                        current_file: entry.archive_name.clone(),
                        processed_files,
                        total_files: plan.total_files,
                        bytes_written: bytes_written.saturating_add(file_bytes),
                        total_bytes: plan.total_bytes,
                        directories_added: summary.directories_added,
                    }));
                };
                let copied = copy_with_progress(
                    &mut source,
                    &mut writer,
                    entry.size,
                    cancel,
                    &entry.source,
                    output,
                    &mut on_progress,
                )?;

                bytes_written = bytes_written.saturating_add(copied);
                processed_files += 1;
                summary.files_added += 1;
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));
            }
        }
    }

    writer.finish()?;
    summary.bytes_written = bytes_written;
    Ok(summary)
}

fn write_tar(
    file: File,
    output: &Path,
    compression: Compression,
    plan: &CreatePlan,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    let stream = match compression {
        Compression::Tar => TarStream::Plain(file),
        Compression::Gzip(level) => TarStream::Gz(flate2::write::GzEncoder::new(
            file,
            flate2::Compression::new(level as u32),
        )),
        Compression::Bzip2(level) => TarStream::Bz(bzip2::write::BzEncoder::new(
            file,
            bzip2::Compression::new(level as u32),
        )),
        Compression::Xz(level) => TarStream::Xz(Box::new(
            lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(level as u32))
                .map_err(|error| {
                    CreateError::Archive(format!("Could not start XZ encoder: {error}"))
                })?,
        )),
        Compression::Zstd(level) => TarStream::Zst(
            zstd::stream::write::Encoder::new(file, level)
                .map_err(|error| io_error("start Zstandard encoder", output, error))?,
        ),
        _ => unreachable!("ZIP is handled separately"),
    };

    let mut builder = tar::Builder::new(stream);
    let mut summary = CreateSummary {
        warnings: plan.warnings.clone(),
        skipped_entries: plan.skipped_entries,
        ..Default::default()
    };
    let mut bytes_written = 0_u64;
    let mut processed_files = 0_usize;

    for entry in &plan.entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(CreateError::Cancelled);
        }

        let metadata = fs::symlink_metadata(&entry.source)
            .map_err(|error| io_error("inspect source", &entry.source, error))?;

        match entry.kind {
            PlannedKind::Directory => {
                let mut header = tar::Header::new_gnu();
                header.set_metadata(&metadata);
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_cksum();
                builder
                    .append_data(&mut header, &entry.archive_name, io::empty())
                    .map_err(|error| io_error("write archive entry", output, error))?;
                summary.directories_added += 1;
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));
            }
            PlannedKind::File => {
                let mut source = File::open(&entry.source)
                    .map_err(|error| io_error("open source file", &entry.source, error))?;
                let mut header = tar::Header::new_gnu();
                header.set_metadata(&metadata);
                header.set_size(metadata.len());
                header.set_cksum();

                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));

                let mut file_bytes = 0_u64;
                let mut last_emit = Instant::now();
                let mut on_chunk = |written: u64| {
                    emit(CreateEvent::Progress(CreateProgress {
                        current_file: entry.archive_name.clone(),
                        processed_files,
                        total_files: plan.total_files,
                        bytes_written: bytes_written.saturating_add(written),
                        total_bytes: plan.total_bytes,
                        directories_added: summary.directories_added,
                    }));
                };

                {
                    let mut reader = ProgressReader {
                        inner: &mut source,
                        cancel,
                        bytes_read: &mut file_bytes,
                        last_emit: &mut last_emit,
                        on_chunk: &mut on_chunk,
                    };
                    builder
                        .append_data(&mut header, &entry.archive_name, &mut reader)
                        .map_err(|error| {
                            if error.kind() == io::ErrorKind::Interrupted
                                && cancel.load(Ordering::Relaxed)
                            {
                                CreateError::Cancelled
                            } else {
                                io_error("write archive entry", output, error)
                            }
                        })?;
                }

                on_chunk(file_bytes);
                bytes_written = bytes_written.saturating_add(file_bytes);
                processed_files += 1;
                summary.files_added += 1;
                emit(CreateEvent::Progress(CreateProgress {
                    current_file: entry.archive_name.clone(),
                    processed_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                    directories_added: summary.directories_added,
                }));
            }
        }
    }

    let stream = builder
        .into_inner()
        .map_err(|error| io_error("finish archive", output, error))?;
    stream
        .finish()
        .map_err(|error| io_error("finish archive", output, error))?;

    summary.bytes_written = bytes_written;
    Ok(summary)
}

fn copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    expected_size: u64,
    cancel: &AtomicBool,
    source: &Path,
    output: &Path,
    on_progress: &mut dyn FnMut(u64),
) -> Result<u64, CreateError> {
    let mut buffer = [0_u8; COPY_BUFFER_SIZE];
    let mut written = 0_u64;
    let mut last_emit = Instant::now();

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CreateError::Cancelled);
        }

        let read = reader
            .read(&mut buffer)
            .map_err(|error| io_error("read source file", source, error))?;
        if read == 0 {
            break;
        }

        writer
            .write_all(&buffer[..read])
            .map_err(|error| io_error("write archive entry", output, error))?;
        written = written.saturating_add(read as u64);

        if last_emit.elapsed() >= PROGRESS_INTERVAL {
            on_progress(written);
            last_emit = Instant::now();
        }
    }

    if written != expected_size {
        // The file changed size while it was being compressed. The archive is
        // still valid; report the actual byte count.
        on_progress(written);
    }

    Ok(written)
}

struct ProgressReader<'a, R: Read> {
    inner: R,
    cancel: &'a AtomicBool,
    bytes_read: &'a mut u64,
    last_emit: &'a mut Instant,
    on_chunk: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "archive creation cancelled",
            ));
        }

        let read = self.inner.read(buffer)?;
        if read > 0 {
            *self.bytes_read = self.bytes_read.saturating_add(read as u64);
            if self.last_emit.elapsed() >= PROGRESS_INTERVAL {
                (self.on_chunk)(*self.bytes_read);
                *self.last_emit = Instant::now();
            }
        }
        Ok(read)
    }
}

enum TarStream {
    Plain(File),
    Gz(flate2::write::GzEncoder<File>),
    Bz(bzip2::write::BzEncoder<File>),
    Xz(Box<lzma_rust2::XzWriter<File>>),
    Zst(zstd::stream::write::Encoder<'static, File>),
}

impl TarStream {
    fn finish(self) -> io::Result<()> {
        match self {
            Self::Plain(mut file) => file.flush(),
            Self::Gz(encoder) => encoder.finish().map(|_| ()),
            Self::Bz(encoder) => encoder.finish().map(|_| ()),
            Self::Xz(encoder) => encoder
                .finish()
                .map(|_| ())
                .map_err(|error| io::Error::other(error.to_string())),
            Self::Zst(encoder) => encoder.finish().map(|_| ()),
        }
    }
}

impl Write for TarStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(file) => file.write(buffer),
            Self::Gz(encoder) => encoder.write(buffer),
            Self::Bz(encoder) => encoder.write(buffer),
            Self::Xz(encoder) => encoder.write(buffer),
            Self::Zst(encoder) => encoder.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(file) => file.flush(),
            Self::Gz(encoder) => encoder.flush(),
            Self::Bz(encoder) => encoder.flush(),
            Self::Xz(encoder) => encoder.flush(),
            Self::Zst(encoder) => encoder.flush(),
        }
    }
}

struct OutputGuard {
    path: PathBuf,
    armed: bool,
}

impl OutputGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for OutputGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn clean_archive_component(name: &str) -> String {
    name.replace('\\', "/").trim_matches('/').to_owned()
}

fn ensure_trailing_slash(name: &str) -> String {
    if name.ends_with('/') {
        name.to_owned()
    } else {
        format!("{name}/")
    }
}

fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(warning);
    } else if warnings.len() == MAX_WARNINGS {
        warnings.push("Additional warnings were omitted.".to_owned());
    }
}

fn io_error(action: &str, path: &Path, source: io::Error) -> CreateError {
    CreateError::IoContext {
        action: action.to_owned(),
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{ArchiveFormat, list_entries};
    use crate::extract::{
        ExtractionLimits, ExtractionSelection, extract_archive as extract_archive_contents,
    };
    use std::sync::atomic::AtomicU64;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let counter = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "craftpack-create-test-{}-{label}-{counter}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn run_create(
        output: &Path,
        format: CreateFormat,
        sources: &[PathBuf],
    ) -> Result<CreateSummary, CreateError> {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        create_archive(
            output,
            Compression::new(format, ZipMethod::Deflate, 6),
            sources,
            &cancel,
            &mut |event| events.push(event),
        )
    }

    fn sample_tree(dir: &Path) -> PathBuf {
        let source = dir.join("project");
        fs::create_dir_all(source.join("src")).unwrap();
        fs::write(source.join("README.md"), b"readme").unwrap();
        fs::write(source.join("src/main.rs"), b"fn main() {}").unwrap();
        fs::write(source.join("src/empty.txt"), b"").unwrap();
        source
    }

    #[test]
    fn zip_methods_preserve_contents_and_report_final_size() {
        let dir = TestDir::new("methods");
        let source = sample_tree(dir.path());
        for (method, codec) in [
            (ZipMethod::Store, CompressionMethod::Stored),
            (ZipMethod::Deflate, CompressionMethod::Deflated),
            (ZipMethod::Bzip2, CompressionMethod::Bzip2),
            (ZipMethod::Zstd, CompressionMethod::Zstd),
        ] {
            let output = dir.path().join(format!("{method:?}.zip"));
            let compression = Compression::new(CreateFormat::Zip, method, 6);
            let level = compression.presets()[1];
            let summary = create_archive(
                &output,
                Compression::new(CreateFormat::Zip, method, level),
                std::slice::from_ref(&source),
                &AtomicBool::new(false),
                &mut |_| {},
            )
            .unwrap();
            assert_eq!(summary.archive_bytes, fs::metadata(&output).unwrap().len());
            assert_eq!(summary.bytes_written, 18);
            let mut archive = zip::ZipArchive::new(File::open(&output).unwrap()).unwrap();
            for name in [
                "project/README.md",
                "project/src/empty.txt",
                "project/src/main.rs",
            ] {
                let mut entry = archive.by_name(name).unwrap();
                assert_eq!(entry.compression(), codec);
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, fs::read(dir.path().join(name)).unwrap());
            }
        }
    }

    #[test]
    fn presets_fit_their_encoder_and_hidden_levels_are_ignored() {
        for format in CreateFormat::ALL {
            for method in ZipMethod::ALL {
                let settings = Compression::new(format, method, -42);
                if let Some((_, range)) = settings.levels() {
                    for level in settings.presets() {
                        assert!(range.contains(&level));
                    }
                } else {
                    assert!(
                        format == CreateFormat::Tar
                            || (format == CreateFormat::Zip && method == ZipMethod::Store)
                    );
                }
            }
        }
        assert!(
            Compression::new(CreateFormat::Tar, ZipMethod::Zstd, -42)
                .levels()
                .is_none()
        );
        assert!(
            Compression::new(CreateFormat::Zip, ZipMethod::Store, -42)
                .levels()
                .is_none()
        );
    }

    #[test]
    fn cancellation_removes_partial_archive() {
        let dir = TestDir::new("cancel");
        let source = sample_tree(dir.path());
        let output = dir.path().join("cancel.zip");
        let cancel = AtomicBool::new(false);
        let result = create_archive(
            &output,
            Compression::ZipStore,
            &[source],
            &cancel,
            &mut |event| {
                if matches!(event, CreateEvent::Started { .. }) {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        );
        assert!(matches!(result, Err(CreateError::Cancelled)));
        assert!(!output.exists());
    }

    #[test]
    fn invalid_levels_do_not_create_output() {
        let dir = TestDir::new("bad-level");
        let source = sample_tree(dir.path());
        let output = dir.path().join("new/output");
        for compression in [
            Compression::ZipDeflate(10),
            Compression::Bzip2(0),
            Compression::Zstd(-8),
            Compression::Xz(-1),
        ] {
            assert!(matches!(
                create_archive(
                    &output,
                    compression,
                    std::slice::from_ref(&source),
                    &AtomicBool::new(false),
                    &mut |_| {}
                ),
                Err(CreateError::Archive(_))
            ));
            assert!(!output.parent().unwrap().exists());
        }
    }

    #[test]
    fn zip64_reserves_space_for_expansion() {
        let limit = u64::from(u32::MAX);
        assert!(!needs_zip64(1 << 30, false));
        assert!(!needs_zip64(limit - 1, true));
        assert!(needs_zip64(limit - 1, false));
        assert!(needs_zip64(limit, true));
        assert!(needs_zip64(limit + 1, false));
    }

    #[test]
    #[ignore = "streams more than 4 GiB through the ZIP writer and reader"]
    fn zip64_large_entry_round_trip() {
        let dir = TestDir::new("zip64");
        let source = dir.path().join("large");
        let size = (1_u64 << 32) + 1;
        File::create(&source).unwrap().set_len(size).unwrap();
        let output = dir.path().join("large.zip");
        create_archive(
            &output,
            Compression::ZipZstd(-1),
            &[source],
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(File::open(output).unwrap()).unwrap();
        let mut entry = archive.by_name("large").unwrap();
        assert_eq!(entry.size(), size);
        assert_eq!(io::copy(&mut entry, &mut io::sink()).unwrap(), size);
    }

    #[test]
    fn verified_zip_excludes_metadata_when_requested() {
        let dir = TestDir::new("metadata");
        let folder = dir.path.join("contents");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(".DS_Store"), b"hidden").unwrap();
        fs::write(folder.join("example.txt"), b"kept").unwrap();
        let output = dir.path.join("filtered.zip");
        let options = CreateOptions {
            exclude_metadata: true,
            verify: true,
            ..Default::default()
        };
        create_with_options(
            &output,
            Compression::ZipDeflate(6),
            &[folder],
            &options,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        let entries = crate::archive::list_entries(&output).unwrap();
        assert!(
            entries
                .iter()
                .any(|entry| entry.name.ends_with("example.txt"))
        );
        assert!(
            !entries
                .iter()
                .any(|entry| entry.name.ends_with(".DS_Store"))
        );
    }

    #[test]
    fn creates_zip_and_extracts_it_again() {
        let dir = TestDir::new("zip-roundtrip");
        let source = sample_tree(dir.path());
        let output = dir.path().join("project.zip");

        let summary = run_create(&output, CreateFormat::Zip, &[source]).unwrap();
        assert_eq!(summary.files_added, 3);
        assert!(summary.directories_added >= 2);

        let entries = list_entries(&output).unwrap();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"project/README.md"));
        assert!(names.contains(&"project/src/main.rs"));
        assert!(names.contains(&"project/"));

        let destination = dir.path().join("out");
        let cancel = AtomicBool::new(false);
        let extracted = extract_archive_contents(
            &output,
            &destination,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        assert_eq!(extracted.files_extracted, 3);
        assert_eq!(
            fs::read(destination.join("project/README.md")).unwrap(),
            b"readme"
        );
        assert_eq!(
            fs::read(destination.join("project/src/main.rs")).unwrap(),
            b"fn main() {}"
        );
    }

    #[test]
    fn creates_every_tar_flavour_and_extracts_it_again() {
        let dir = TestDir::new("tar-roundtrip");
        let source = sample_tree(dir.path());

        for format in [
            CreateFormat::Tar,
            CreateFormat::TarGz,
            CreateFormat::TarBz2,
            CreateFormat::TarXz,
            CreateFormat::TarZst,
        ] {
            let output = dir.path().join(format!("project.{}", format.extension()));
            let summary = run_create(&output, format, std::slice::from_ref(&source)).unwrap();
            assert_eq!(summary.files_added, 3, "{format:?}");
            assert_eq!(summary.archive_bytes, fs::metadata(&output).unwrap().len());

            let entries = list_entries(&output).unwrap();
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.name == "project/src/main.rs"),
                "{format:?}"
            );

            let destination = dir.path().join(format!("out-{}", format.extension()));
            let cancel = AtomicBool::new(false);
            let extracted = extract_archive_contents(
                &output,
                &destination,
                &ExtractionSelection::All,
                &ExtractionLimits::default(),
                &cancel,
                &mut |_| {},
            )
            .unwrap();
            assert_eq!(extracted.files_extracted, 3, "{format:?}");
            assert_eq!(
                fs::read(destination.join("project/src/main.rs")).unwrap(),
                b"fn main() {}",
                "{format:?}"
            );
        }
    }

    #[test]
    fn refuses_to_overwrite_an_existing_archive() {
        let dir = TestDir::new("no-overwrite");
        let source = sample_tree(dir.path());
        let output = dir.path().join("project.zip");
        fs::write(&output, b"existing").unwrap();

        let result = run_create(&output, CreateFormat::Zip, &[source]);

        assert!(matches!(result, Err(CreateError::DestinationExists(_))));
        assert_eq!(fs::read(&output).unwrap(), b"existing");
    }

    #[test]
    fn requires_at_least_one_source() {
        let dir = TestDir::new("no-sources");
        let output = dir.path().join("empty.zip");

        let result = run_create(&output, CreateFormat::Zip, &[]);

        assert!(matches!(result, Err(CreateError::NoSources)));
        assert!(!output.exists());
    }

    #[test]
    fn detects_supported_output_extensions() {
        for format in CreateFormat::ALL {
            assert!(CreateFormat::is_supported_extension(format.extension()));
        }
        assert!(CreateFormat::is_supported_extension("7z"));
        assert!(ArchiveFormat::from_path(Path::new("a.tar.gz")).is_some());
    }

    #[test]
    fn creates_and_decrypts_7z_archive_round_trip() {
        let dir = TestDir::new("sevenz-round-trip");
        let src_dir = dir.path.join("input");
        fs::create_dir_all(&src_dir).unwrap();
        let file_a = src_dir.join("note.txt");
        fs::write(&file_a, b"open source 7z payload").unwrap();

        let archive = dir.path.join("bundle.7z");
        let cancel = AtomicBool::new(false);
        let options = CreateOptions {
            password: Arc::new(zeroize::Zeroizing::new("secret-pass".to_owned())),
            verify: true,
            ..Default::default()
        };
        let summary = create_with_options(
            &archive,
            Compression::SevenZ(5),
            &[file_a],
            &options,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(summary.files_added, 1);

        let entries = crate::archive::list_with_password(&archive, "secret-pass", &cancel).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].encrypted);

        let test_summary =
            crate::test_archive::test_with_password(&archive, "secret-pass", &cancel, &mut |_| {})
                .unwrap();
        assert_eq!(test_summary.files_checked, 1);

        let out_dir = dir.path.join("out");
        let extract_summary = crate::extract::extract_with_password(
            &archive,
            "secret-pass",
            &out_dir,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(extract_summary.files_extracted, 1);
        assert_eq!(
            fs::read(out_dir.join("note.txt")).unwrap(),
            b"open source 7z payload"
        );
    }
}
