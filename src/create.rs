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

/// Container written by the compression feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreateFormat {
    #[default]
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
}

impl CreateFormat {
    pub const ALL: [CreateFormat; 6] = [
        CreateFormat::Zip,
        CreateFormat::Tar,
        CreateFormat::TarGz,
        CreateFormat::TarBz2,
        CreateFormat::TarXz,
        CreateFormat::TarZst,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP (deflate)",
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
    format: CreateFormat,
    sources: Vec<PathBuf>,
    level: u8,
) -> CreateHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (sender, receiver) = mpsc::channel();

    std::thread::spawn(move || {
        let event_sender = sender.clone();
        let mut emit = move |event| {
            let _ = event_sender.send(event);
        };

        match create_archive(&output, format, &sources, level, &worker_cancel, &mut emit) {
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
pub fn create_archive(
    output: &Path,
    format: CreateFormat,
    sources: &[PathBuf],
    level: u8,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    if sources.is_empty() {
        return Err(CreateError::NoSources);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(CreateError::Cancelled);
    }

    let plan = plan_sources(sources, cancel)?;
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

    let level = level.clamp(1, 9);
    let summary = match format {
        CreateFormat::Zip => write_zip(file, output, &plan, level, cancel, emit)?,
        _ => write_tar(file, output, format, &plan, level, cancel, emit)?,
    };

    guard.disarm();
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

fn write_zip(
    file: File,
    output: &Path,
    plan: &CreatePlan,
    level: u8,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(i64::from(level)));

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
                writer.start_file(&entry.archive_name, options)?;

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
    format: CreateFormat,
    plan: &CreatePlan,
    level: u8,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(CreateEvent),
) -> Result<CreateSummary, CreateError> {
    let stream = match format {
        CreateFormat::Tar => TarStream::Plain(file),
        CreateFormat::TarGz => TarStream::Gz(flate2::write::GzEncoder::new(
            file,
            flate2::Compression::new(u32::from(level)),
        )),
        CreateFormat::TarBz2 => TarStream::Bz(bzip2::write::BzEncoder::new(
            file,
            bzip2::Compression::new(u32::from(level)),
        )),
        CreateFormat::TarXz => TarStream::Xz(Box::new(
            lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(u32::from(level)))
                .map_err(|error| {
                CreateError::Archive(format!("Could not start XZ encoder: {error}"))
            })?,
        )),
        CreateFormat::TarZst => TarStream::Zst(
            zstd::stream::write::Encoder::new(file, i32::from(level))
                .map_err(|error| io_error("start Zstandard encoder", output, error))?,
        ),
        CreateFormat::Zip => unreachable!("ZIP is handled separately"),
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
        create_archive(output, format, sources, 6, &cancel, &mut |event| {
            events.push(event)
        })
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
            assert!(output.exists(), "{format:?}");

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
        assert!(!CreateFormat::is_supported_extension("rar"));
        assert!(ArchiveFormat::from_path(Path::new("a.tar.gz")).is_some());
    }
}
