use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use zip::ZipArchive;
use zip::result::ZipError;

use crate::archive::{ArchiveFormat, open_tar_reader};

/// Every read is bounded by this buffer; entry contents are never buffered
/// in full and are never written to disk.
const TEST_BUFFER_SIZE: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// Progress for a running archive test.
#[derive(Debug, Clone, Default)]
pub struct TestProgress {
    pub current_file: String,
    pub files_checked: usize,
    pub total_files: usize,
    pub bytes_processed: u64,
    pub total_bytes: u64,
    pub directories_skipped: usize,
}

impl TestProgress {
    /// Fraction complete, preferring byte progress and falling back to file
    /// progress for empty archives or archives with zero-byte entries.
    pub fn fraction(&self) -> f32 {
        if self.total_bytes > 0 {
            (self.bytes_processed as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
        } else if self.total_files > 0 {
            (self.files_checked as f32 / self.total_files as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Result of a completed (or cancelled) archive test.
#[derive(Debug, Clone, Default)]
pub struct TestSummary {
    pub files_checked: usize,
    pub total_files: usize,
    pub directories_skipped: usize,
    pub bytes_checked: u64,
    pub total_bytes: u64,
    pub cancelled: bool,
}

/// Errors reported by an archive test. Each variant maps to one of the
/// result categories requested by the UI.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TestError {
    #[error("Archive testing was cancelled.")]
    Cancelled,
    #[error("Entry '{entry}' is corrupted: {message}")]
    Corrupted { entry: String, message: String },
    #[error("Entry '{entry}' uses unsupported compression method {method}.")]
    UnsupportedCompression { entry: String, method: u16 },
    #[error("Entry '{entry}' is encrypted and requires a password.")]
    Encrypted { entry: String },
    #[error("Could not read entry '{entry}': {message}")]
    Read { entry: String, message: String },
    #[error("The archive is malformed: {message}")]
    Malformed { message: String },
    #[error("Could not open archive: {message}")]
    Io { message: String },
    #[error("Unsupported archive format: {0}")]
    UnsupportedFormat(String),
}

#[derive(Debug, Clone)]
pub enum TestEvent {
    Started {
        total_files: usize,
        total_bytes: u64,
        directories_skipped: usize,
    },
    Progress(TestProgress),
    Finished(TestSummary),
    Failed(String),
}

pub struct TestHandle {
    receiver: Receiver<TestEvent>,
    cancel: Arc<AtomicBool>,
}

impl TestHandle {
    pub fn try_recv(&self) -> Result<TestEvent, TryRecvError> {
        self.receiver.try_recv()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Starts archive testing on a worker thread.
pub fn spawn_archive_test(
    archive_path: PathBuf,
    password: crate::archive::ArchivePassword,
) -> TestHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (sender, receiver) = mpsc::channel();

    std::thread::spawn(move || {
        let event_sender = sender.clone();
        let mut emit = move |event| {
            let _ = event_sender.send(event);
        };

        match test_with_password(&archive_path, &password, &worker_cancel, &mut emit) {
            Ok(summary) => {
                let _ = sender.send(TestEvent::Finished(summary));
            }
            Err(error) => {
                let _ = sender.send(TestEvent::Failed(error.to_string()));
            }
        }
    });

    TestHandle { receiver, cancel }
}

/// Tests any supported archive synchronously. ZIP entries are validated
/// against their CRC32 checksum; TAR streams are fully decompressed so
/// truncated or corrupted streams are reported.
///
/// The caller is responsible for running this off the UI thread. Nothing is
/// written to disk; only a 64 KiB buffer is used per entry.
#[cfg(test)]
pub fn test_archive(
    archive_path: &Path,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    test_with_password(archive_path, "", cancel, emit)
}

pub fn test_with_password(
    archive_path: &Path,
    password: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    match ArchiveFormat::detect(archive_path) {
        Ok(ArchiveFormat::Rar) => test_rar(archive_path, password, cancel, emit),
        Ok(ArchiveFormat::SevenZ) => test_7z_archive(archive_path, password, cancel, emit),
        Ok(ArchiveFormat::Zip) => test_zip_archive(archive_path, password, cancel, emit),
        Ok(format) => test_tar_archive(archive_path, format, cancel, emit),
        Err(error) => Err(TestError::UnsupportedFormat(error.to_string())),
    }
}

fn test_rar(
    path: &Path,
    password: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    use crate::archive::rar;
    let result = rar::with_cancel(cancel, |token| {
        let set = rar::open(path, password, token).map_err(|e| TestError::Malformed {
            message: e.to_string(),
        })?;
        let mut sizes = std::collections::HashMap::new();
        let mut summary = TestSummary::default();
        for (key, entry) in set.keys.iter().zip(&set.entries) {
            if entry.is_dir {
                summary.directories_skipped += 1;
                continue;
            }
            summary.total_files += 1;
            summary.total_bytes = summary.total_bytes.saturating_add(entry.size);
            sizes.insert(key.as_slice(), entry);
        }
        emit(TestEvent::Started {
            total_files: summary.total_files,
            total_bytes: summary.total_bytes,
            directories_skipped: summary.directories_skipped,
        });
        rars::test_volumes_with_options_and_callback(
            &set.volumes,
            rar::options(password, token),
            |meta| {
                if let Some(entry) = sizes.get(meta.name_bytes()) {
                    emit(TestEvent::Progress(TestProgress {
                        current_file: entry.name.clone(),
                        files_checked: summary.files_checked,
                        total_files: summary.total_files,
                        bytes_processed: summary.bytes_checked,
                        total_bytes: summary.total_bytes,
                        directories_skipped: summary.directories_skipped,
                    }));
                    summary.files_checked += 1;
                    summary.bytes_checked = summary.bytes_checked.saturating_add(entry.size);
                }
                Ok(())
            },
        )
        .map_err(|e| TestError::Read {
            entry: "RAR".into(),
            message: e.to_string(),
        })?;
        Ok(summary)
    });
    if cancel.load(Ordering::Relaxed) {
        return Ok(TestSummary {
            cancelled: true,
            ..Default::default()
        });
    }
    result
}

fn test_7z_archive(
    archive_path: &Path,
    password: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(TestSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let pass = if password.is_empty() {
        sevenz_rust2::Password::empty()
    } else {
        sevenz_rust2::Password::new(password)
    };
    let mut reader = match sevenz_rust2::ArchiveReader::open(archive_path, pass) {
        Ok(reader) => reader,
        Err(sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)) => {
            return Err(TestError::Encrypted {
                entry: archive_path.display().to_string(),
            });
        }
        Err(err) => {
            return Err(TestError::Malformed {
                message: err.to_string(),
            });
        }
    };

    let total_files = reader
        .archive()
        .files
        .iter()
        .filter(|e| !e.is_directory())
        .count();
    let directories_skipped = reader.archive().files.len().saturating_sub(total_files);
    let total_bytes: u64 = reader
        .archive()
        .files
        .iter()
        .filter(|e| !e.is_directory())
        .map(|e| e.size())
        .sum();

    emit(TestEvent::Started {
        total_files,
        total_bytes,
        directories_skipped,
    });

    let mut summary = TestSummary {
        total_files,
        total_bytes,
        directories_skipped,
        ..Default::default()
    };
    let mut bytes_processed = 0_u64;
    let mut aborted: Option<TestError> = None;

    let iter_result = reader.for_each_entries(|entry, data_reader| {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            summary.bytes_checked = bytes_processed;
            return Ok(false);
        }
        if entry.is_directory() {
            return Ok(true);
        }

        let name = entry.name().replace('\\', "/");
        emit(TestEvent::Progress(TestProgress {
            current_file: name.clone(),
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));

        let mut buffer = [0_u8; TEST_BUFFER_SIZE];
        let mut entry_bytes = 0_u64;
        let mut last_emit = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                summary.bytes_checked = bytes_processed;
                return Ok(false);
            }
            let read = match data_reader.read(&mut buffer) {
                Ok(n) => n,
                Err(err) => {
                    aborted = Some(classify_read_error(&name, err));
                    return Ok(false);
                }
            };
            if read == 0 {
                break;
            }
            entry_bytes = entry_bytes.saturating_add(read as u64);
            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                emit(TestEvent::Progress(TestProgress {
                    current_file: name.clone(),
                    files_checked: summary.files_checked,
                    total_files,
                    bytes_processed: bytes_processed.saturating_add(entry_bytes),
                    total_bytes,
                    directories_skipped,
                }));
                last_emit = Instant::now();
            }
        }

        bytes_processed = bytes_processed.saturating_add(entry_bytes);
        summary.files_checked += 1;
        summary.bytes_checked = bytes_processed;
        emit(TestEvent::Progress(TestProgress {
            current_file: name,
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));
        Ok(true)
    });

    if let Some(err) = aborted {
        return Err(err);
    }
    match iter_result {
        Ok(_) => Ok(summary),
        Err(sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)) => {
            Err(TestError::Encrypted {
                entry: archive_path.display().to_string(),
            })
        }
        Err(sevenz_rust2::Error::ChecksumVerificationFailed) => Err(TestError::Corrupted {
            entry: archive_path.display().to_string(),
            message: "7z checksum verification failed".to_owned(),
        }),
        Err(err) => Err(TestError::Malformed {
            message: err.to_string(),
        }),
    }
}

fn test_zip_archive(
    archive_path: &Path,
    password: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(TestSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let archive_file = File::open(archive_path).map_err(|error| TestError::Io {
        message: format!("{}: {error}", archive_path.display()),
    })?;
    let mut archive = ZipArchive::new(archive_file).map_err(classify_archive_error)?;

    let (total_files, total_bytes, directories_skipped) =
        match inspect_archive(&mut archive, cancel) {
            Ok(inspection) => inspection,
            Err(TestError::Cancelled) => {
                return Ok(TestSummary {
                    cancelled: true,
                    ..Default::default()
                });
            }
            Err(error) => return Err(error),
        };

    emit(TestEvent::Started {
        total_files,
        total_bytes,
        directories_skipped,
    });

    let mut summary = TestSummary {
        total_files,
        total_bytes,
        directories_skipped,
        ..Default::default()
    };
    let mut bytes_processed = 0_u64;

    for index in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            summary.bytes_checked = bytes_processed;
            return Ok(summary);
        }

        let (name, is_dir, encrypted) = {
            let entry = archive
                .by_index_raw(index)
                .map_err(classify_metadata_error)?;
            (entry.name().to_owned(), entry.is_dir(), entry.encrypted())
        };

        if is_dir {
            continue;
        }

        if encrypted && password.is_empty() {
            return Err(TestError::Encrypted { entry: name });
        }

        emit(TestEvent::Progress(TestProgress {
            current_file: name.clone(),
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));

        let mut entry = if encrypted {
            archive
                .by_index_decrypt(index, password.as_bytes())
                .map_err(|error| classify_entry_error(&name, error))?
        } else {
            archive
                .by_index(index)
                .map_err(|error| classify_entry_error(&name, error))?
        };
        let mut buffer = [0_u8; TEST_BUFFER_SIZE];
        let mut entry_bytes = 0_u64;
        let mut last_emit = Instant::now();

        loop {
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                summary.bytes_checked = bytes_processed;
                return Ok(summary);
            }

            let read = entry
                .read(&mut buffer)
                .map_err(|error| classify_read_error(&name, error))?;
            if read == 0 {
                break;
            }

            entry_bytes = entry_bytes.saturating_add(read as u64);
            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                emit(TestEvent::Progress(TestProgress {
                    current_file: name.clone(),
                    files_checked: summary.files_checked,
                    total_files,
                    bytes_processed: bytes_processed.saturating_add(entry_bytes),
                    total_bytes,
                    directories_skipped,
                }));
                last_emit = Instant::now();
            }
        }

        bytes_processed = bytes_processed.saturating_add(entry_bytes);
        summary.files_checked += 1;
        summary.bytes_checked = bytes_processed;

        emit(TestEvent::Progress(TestProgress {
            current_file: name,
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));
    }

    Ok(summary)
}

fn test_tar_archive(
    archive_path: &Path,
    format: ArchiveFormat,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(TestEvent),
) -> Result<TestSummary, TestError> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(TestSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let (total_files, total_bytes, directories_skipped) =
        match inspect_tar_archive(archive_path, format, cancel) {
            Ok(inspection) => inspection,
            Err(TestError::Cancelled) => {
                return Ok(TestSummary {
                    cancelled: true,
                    ..Default::default()
                });
            }
            Err(error) => return Err(error),
        };

    emit(TestEvent::Started {
        total_files,
        total_bytes,
        directories_skipped,
    });

    let mut summary = TestSummary {
        total_files,
        total_bytes,
        directories_skipped,
        ..Default::default()
    };
    let mut bytes_processed = 0_u64;

    let reader = open_tar_reader(archive_path, format).map_err(tar_open_error)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(tar_stream_error)?;

    for entry in entries {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            summary.bytes_checked = bytes_processed;
            return Ok(summary);
        }

        let mut entry = entry.map_err(tar_stream_error)?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() || !entry_type.is_file() {
            continue;
        }

        let name = entry
            .path()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "<unknown>".to_owned());

        emit(TestEvent::Progress(TestProgress {
            current_file: name.clone(),
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));

        let mut buffer = [0_u8; TEST_BUFFER_SIZE];
        let mut entry_bytes = 0_u64;
        let mut last_emit = Instant::now();

        loop {
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                summary.bytes_checked = bytes_processed;
                return Ok(summary);
            }

            let read = entry.read(&mut buffer).map_err(|error| TestError::Read {
                entry: name.clone(),
                message: error.to_string(),
            })?;
            if read == 0 {
                break;
            }

            entry_bytes = entry_bytes.saturating_add(read as u64);
            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                emit(TestEvent::Progress(TestProgress {
                    current_file: name.clone(),
                    files_checked: summary.files_checked,
                    total_files,
                    bytes_processed: bytes_processed.saturating_add(entry_bytes),
                    total_bytes,
                    directories_skipped,
                }));
                last_emit = Instant::now();
            }
        }

        bytes_processed = bytes_processed.saturating_add(entry_bytes);
        summary.files_checked += 1;
        summary.bytes_checked = bytes_processed;

        emit(TestEvent::Progress(TestProgress {
            current_file: name,
            files_checked: summary.files_checked,
            total_files,
            bytes_processed,
            total_bytes,
            directories_skipped,
        }));
    }

    Ok(summary)
}

fn inspect_tar_archive(
    archive_path: &Path,
    format: ArchiveFormat,
    cancel: &AtomicBool,
) -> Result<(usize, u64, usize), TestError> {
    let mut total_files = 0_usize;
    let mut total_bytes = 0_u64;
    let mut directories_skipped = 0_usize;

    let reader = open_tar_reader(archive_path, format).map_err(tar_open_error)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(tar_stream_error)?;

    for entry in entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(TestError::Cancelled);
        }

        let entry = entry.map_err(tar_stream_error)?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            directories_skipped += 1;
        } else if entry_type.is_file() {
            total_files += 1;
            total_bytes = total_bytes.saturating_add(entry.header().size().unwrap_or(0));
        }
    }

    Ok((total_files, total_bytes, directories_skipped))
}

fn tar_open_error(error: anyhow::Error) -> TestError {
    TestError::Malformed {
        message: error.to_string(),
    }
}

fn tar_stream_error(error: io::Error) -> TestError {
    TestError::Malformed {
        message: error.to_string(),
    }
}

fn inspect_archive(
    archive: &mut ZipArchive<File>,
    cancel: &AtomicBool,
) -> Result<(usize, u64, usize), TestError> {
    let mut total_files = 0_usize;
    let mut total_bytes = 0_u64;
    let mut directories_skipped = 0_usize;

    for index in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(TestError::Cancelled);
        }

        let entry = archive
            .by_index_raw(index)
            .map_err(classify_metadata_error)?;

        if entry.is_dir() {
            directories_skipped += 1;
        } else {
            total_files += 1;
            total_bytes = total_bytes.saturating_add(entry.size());
        }
    }

    Ok((total_files, total_bytes, directories_skipped))
}

fn classify_archive_error(error: ZipError) -> TestError {
    match error {
        ZipError::InvalidArchive(message) => TestError::Malformed {
            message: message.into_owned(),
        },
        ZipError::Io(error) => TestError::Io {
            message: error.to_string(),
        },
        other => TestError::Malformed {
            message: other.to_string(),
        },
    }
}

fn classify_metadata_error(error: ZipError) -> TestError {
    match error {
        ZipError::InvalidArchive(message) => TestError::Malformed {
            message: message.into_owned(),
        },
        ZipError::Io(error) => TestError::Read {
            entry: "archive metadata".to_owned(),
            message: error.to_string(),
        },
        other => TestError::Malformed {
            message: other.to_string(),
        },
    }
}

fn classify_entry_error(entry: &str, error: ZipError) -> TestError {
    match error {
        ZipError::UnsupportedArchive(message) if message == ZipError::PASSWORD_REQUIRED => {
            TestError::Encrypted {
                entry: entry.to_owned(),
            }
        }
        ZipError::InvalidPassword => TestError::Encrypted {
            entry: entry.to_owned(),
        },
        ZipError::CompressionMethodNotSupported(method) => TestError::UnsupportedCompression {
            entry: entry.to_owned(),
            method,
        },
        ZipError::InvalidArchive(message) => TestError::Malformed {
            message: message.into_owned(),
        },
        ZipError::FileNotFound => TestError::Malformed {
            message: format!("Entry '{entry}' was not found in the archive."),
        },
        ZipError::Io(error) => TestError::Read {
            entry: entry.to_owned(),
            message: error.to_string(),
        },
        other => TestError::Read {
            entry: entry.to_owned(),
            message: other.to_string(),
        },
    }
}

fn classify_read_error(entry: &str, error: io::Error) -> TestError {
    let message = error.to_string();

    // The zip crate's CRC reader reports a mismatch as InvalidData with the
    // message "Invalid checksum" when the entry reaches end-of-file.
    if error.kind() == io::ErrorKind::InvalidData && message.contains("Invalid checksum") {
        TestError::Corrupted {
            entry: entry.to_owned(),
            message,
        }
    } else {
        TestError::Read {
            entry: entry.to_owned(),
            message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::sync::atomic::AtomicU64;
    use zip::write::SimpleFileOptions;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let counter = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "craftpack-test-archive-{}-{label}-{counter}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }

        writer.finish().unwrap();
    }

    fn write_zip_tree(path: &Path, directories: &[&str], files: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for directory in directories {
            writer.add_directory(*directory, options).unwrap();
        }
        for (name, data) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }

        writer.finish().unwrap();
    }

    struct RawEntry<'a> {
        name: &'a str,
        data: &'a [u8],
        crc: u32,
        method: u16,
        flags: u16,
    }

    /// Writes a stored-method ZIP by hand so tests can control the checksum,
    /// compression method and encryption flag.
    fn write_raw_zip(path: &Path, entries: &[RawEntry<'_>]) {
        let mut file_bytes = Vec::new();
        let mut central_directory = Vec::new();

        for entry in entries {
            let name_bytes = entry.name.as_bytes();
            let local_offset = file_bytes.len() as u32;

            file_bytes.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            file_bytes.extend_from_slice(&20_u16.to_le_bytes());
            file_bytes.extend_from_slice(&entry.flags.to_le_bytes());
            file_bytes.extend_from_slice(&entry.method.to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(&entry.crc.to_le_bytes());
            file_bytes.extend_from_slice(&(entry.data.len() as u32).to_le_bytes());
            file_bytes.extend_from_slice(&(entry.data.len() as u32).to_le_bytes());
            file_bytes.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(name_bytes);
            file_bytes.extend_from_slice(entry.data);

            central_directory.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central_directory.extend_from_slice(&0x0314_u16.to_le_bytes());
            central_directory.extend_from_slice(&20_u16.to_le_bytes());
            central_directory.extend_from_slice(&entry.flags.to_le_bytes());
            central_directory.extend_from_slice(&entry.method.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&entry.crc.to_le_bytes());
            central_directory.extend_from_slice(&(entry.data.len() as u32).to_le_bytes());
            central_directory.extend_from_slice(&(entry.data.len() as u32).to_le_bytes());
            central_directory.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u32.to_le_bytes());
            central_directory.extend_from_slice(&local_offset.to_le_bytes());
            central_directory.extend_from_slice(name_bytes);
        }

        let central_offset = file_bytes.len() as u32;
        let central_size = central_directory.len() as u32;
        file_bytes.extend_from_slice(&central_directory);
        file_bytes.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        file_bytes.extend_from_slice(&0_u16.to_le_bytes());
        file_bytes.extend_from_slice(&0_u16.to_le_bytes());
        file_bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        file_bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        file_bytes.extend_from_slice(&central_size.to_le_bytes());
        file_bytes.extend_from_slice(&central_offset.to_le_bytes());
        file_bytes.extend_from_slice(&0_u16.to_le_bytes());

        fs::write(path, file_bytes).unwrap();
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn run_test(path: &Path) -> (Result<TestSummary, TestError>, Vec<TestEvent>) {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let result = test_archive(path, &cancel, &mut |event| events.push(event));
        (result, events)
    }

    #[test]
    fn progress_fraction_uses_bytes_then_files() {
        let by_bytes = TestProgress {
            files_checked: 1,
            total_files: 4,
            bytes_processed: 50,
            total_bytes: 100,
            ..Default::default()
        };
        assert!((by_bytes.fraction() - 0.5).abs() < f32::EPSILON);

        let by_files = TestProgress {
            files_checked: 1,
            total_files: 4,
            ..Default::default()
        };
        assert!((by_files.fraction() - 0.25).abs() < f32::EPSILON);

        assert_eq!(TestProgress::default().fraction(), 0.0);
    }

    #[test]
    fn valid_archive_passes() {
        let dir = TestDir::new("valid");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let (result, events) = run_test(&archive);
        let summary = result.unwrap();

        assert_eq!(summary.files_checked, 2);
        assert_eq!(summary.total_files, 2);
        assert_eq!(summary.bytes_checked, 11);
        assert_eq!(summary.total_bytes, 11);
        assert_eq!(summary.directories_skipped, 0);
        assert!(!summary.cancelled);

        let started = events.iter().find_map(|event| match event {
            TestEvent::Started {
                total_files,
                total_bytes,
                directories_skipped,
            } => Some((*total_files, *total_bytes, *directories_skipped)),
            _ => None,
        });
        assert_eq!(started, Some((2, 11, 0)));
    }

    #[test]
    fn corrupted_checksum_is_reported() {
        let dir = TestDir::new("checksum");
        let archive = dir.path.join("archive.zip");
        let data = b"hello";
        write_raw_zip(
            &archive,
            &[RawEntry {
                name: "bad.txt",
                data,
                crc: crc32(data) ^ 0xFFFF_FFFF,
                method: 0,
                flags: 0,
            }],
        );

        let (result, _) = run_test(&archive);

        match result.unwrap_err() {
            TestError::Corrupted { entry, .. } => assert_eq!(entry, "bad.txt"),
            other => panic!("expected corrupted entry, got {other:?}"),
        }
    }

    #[test]
    fn empty_archive_passes() {
        let dir = TestDir::new("empty");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[]);

        let (result, _) = run_test(&archive);
        let summary = result.unwrap();

        assert_eq!(summary.files_checked, 0);
        assert_eq!(summary.total_files, 0);
        assert_eq!(summary.bytes_checked, 0);
        assert!(!summary.cancelled);
    }

    #[test]
    fn directory_only_archive_skips_directories() {
        let dir = TestDir::new("directories");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(&archive, &["empty/", "nested/empty/"], &[]);

        let (result, _) = run_test(&archive);
        let summary = result.unwrap();

        assert_eq!(summary.files_checked, 0);
        assert_eq!(summary.total_files, 0);
        assert_eq!(summary.directories_skipped, 2);
        assert!(!summary.cancelled);
    }

    #[test]
    fn multiple_files_are_all_checked() {
        let dir = TestDir::new("multiple");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[
                ("one.txt", b"one"),
                ("two.txt", b"two-two"),
                ("nested/three.txt", b"three"),
            ],
        );

        let (result, events) = run_test(&archive);
        let summary = result.unwrap();

        assert_eq!(summary.files_checked, 3);
        assert_eq!(summary.total_files, 3);
        assert_eq!(summary.bytes_checked, 15);

        let progress: Vec<&TestProgress> = events
            .iter()
            .filter_map(|event| match event {
                TestEvent::Progress(progress) => Some(progress),
                _ => None,
            })
            .collect();
        assert!(!progress.is_empty());
        assert_eq!(
            progress.last().map(|progress| progress.files_checked),
            Some(3)
        );
        assert_eq!(
            progress.last().map(|progress| progress.bytes_processed),
            Some(15)
        );
    }

    #[test]
    fn unsupported_compression_method_is_reported() {
        let dir = TestDir::new("unsupported");
        let archive = dir.path.join("archive.zip");
        let data = b"hello";
        write_raw_zip(
            &archive,
            &[RawEntry {
                name: "method1.txt",
                data,
                crc: crc32(data),
                method: 1,
                flags: 0,
            }],
        );

        let (result, _) = run_test(&archive);

        match result.unwrap_err() {
            TestError::UnsupportedCompression { entry, method } => {
                assert_eq!(entry, "method1.txt");
                assert_eq!(method, 1);
            }
            other => panic!("expected unsupported compression, got {other:?}"),
        }
    }

    #[test]
    fn encrypted_entry_is_reported() {
        let dir = TestDir::new("encrypted");
        let archive = dir.path.join("archive.zip");
        let data = b"hello";
        write_raw_zip(
            &archive,
            &[RawEntry {
                name: "secret.txt",
                data,
                crc: crc32(data),
                method: 0,
                flags: 1,
            }],
        );

        let (result, _) = run_test(&archive);

        match result.unwrap_err() {
            TestError::Encrypted { entry } => assert_eq!(entry, "secret.txt"),
            other => panic!("expected encrypted entry, got {other:?}"),
        }
    }

    #[test]
    fn cancellation_before_start_stops_processing() {
        let dir = TestDir::new("cancelled-before");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[("one.txt", b"one"), ("two.txt", b"two")]);

        let cancel = AtomicBool::new(true);
        let mut events = Vec::new();
        let result = test_archive(&archive, &cancel, &mut |event| events.push(event));
        let summary = result.unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.files_checked, 0);
        assert!(events.is_empty());
    }

    #[test]
    fn cancellation_stops_before_the_next_file() {
        let dir = TestDir::new("cancelled-during");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[
                ("one.txt", b"one"),
                ("two.txt", b"two"),
                ("three.txt", b"three"),
            ],
        );

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_from_event = Arc::clone(&cancel);
        let result = test_archive(&archive, &cancel, &mut |event| {
            if let TestEvent::Progress(progress) = event
                && progress.files_checked >= 1
            {
                cancel_from_event.store(true, Ordering::Relaxed);
            }
        });
        let summary = result.unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.files_checked, 1);
        assert!(summary.bytes_checked <= 15);
    }

    #[test]
    fn malformed_archive_is_reported() {
        let dir = TestDir::new("malformed");
        let archive = dir.path.join("archive.zip");
        fs::write(&archive, b"this is not a zip archive").unwrap();

        let (result, _) = run_test(&archive);

        match result.unwrap_err() {
            TestError::Malformed { .. } => {}
            other => panic!("expected malformed archive, got {other:?}"),
        }
    }

    #[test]
    fn testing_does_not_write_files_to_disk() {
        let dir = TestDir::new("no-writes");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let before: Vec<_> = fs::read_dir(&dir.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();

        let (result, _) = run_test(&archive);
        result.unwrap();

        let after: Vec<_> = fs::read_dir(&dir.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();

        assert_eq!(before, after);
        assert!(!dir.path.join("hello.txt").exists());
        assert!(!dir.path.join("folder").exists());
    }

    fn write_tar_archive(path: &Path, format: ArchiveFormat, files: &[(&str, &[u8])]) {
        fn fill<W: Write>(writer: W, files: &[(&str, &[u8])]) -> W {
            let mut builder = tar::Builder::new(writer);
            for (name, data) in files {
                let is_dir = name.ends_with('/');
                let mut header = tar::Header::new_gnu();
                if is_dir {
                    header.set_entry_type(tar::EntryType::Directory);
                    header.set_size(0);
                    header.set_mode(0o755);
                } else {
                    header.set_size(data.len() as u64);
                    header.set_mode(0o644);
                }
                header.set_cksum();
                builder.append_data(&mut header, name, *data).unwrap();
            }
            builder.into_inner().unwrap()
        }

        let file = File::create(path).unwrap();
        match format {
            ArchiveFormat::Tar => {
                let _ = fill(file, files);
            }
            ArchiveFormat::TarGz => {
                fill(
                    flate2::write::GzEncoder::new(file, flate2::Compression::default()),
                    files,
                )
                .finish()
                .unwrap();
            }
            ArchiveFormat::TarBz2 => {
                fill(
                    bzip2::write::BzEncoder::new(file, bzip2::Compression::default()),
                    files,
                )
                .finish()
                .unwrap();
            }
            ArchiveFormat::TarXz => {
                fill(
                    lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(3)).unwrap(),
                    files,
                )
                .finish()
                .unwrap();
            }
            ArchiveFormat::TarZst => {
                fill(zstd::Encoder::new(file, 3).unwrap(), files)
                    .finish()
                    .unwrap();
            }
            ArchiveFormat::Zip | ArchiveFormat::SevenZ | ArchiveFormat::Rar => unreachable!(),
        }
    }

    #[test]
    fn valid_tar_gz_passes() {
        let dir = TestDir::new("valid-tar-gz");
        let archive = dir.path.join("archive.tar.gz");
        write_tar_archive(
            &archive,
            ArchiveFormat::TarGz,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let (result, events) = run_test(&archive);
        let summary = result.unwrap();

        assert_eq!(summary.files_checked, 2);
        assert_eq!(summary.bytes_checked, 11);
        assert!(!summary.cancelled);
        assert!(events.iter().any(|event| matches!(
            event,
            TestEvent::Started {
                total_files: 2,
                total_bytes: 11,
                ..
            }
        )));
    }

    #[test]
    fn tar_bz2_and_zst_pass_and_skip_directories() {
        for format in [
            ArchiveFormat::TarBz2,
            ArchiveFormat::TarXz,
            ArchiveFormat::TarZst,
        ] {
            let dir = TestDir::new("valid-tar");
            let archive = dir.path.join(format!("archive.{}", format.extension()));
            write_tar_archive(
                &archive,
                format,
                &[("empty/", b""), ("one.txt", b"one"), ("two.txt", b"two")],
            );

            let (result, _) = run_test(&archive);
            let summary = result.unwrap();

            assert_eq!(summary.files_checked, 2, "{format:?}");
            assert_eq!(summary.bytes_checked, 6, "{format:?}");
            assert_eq!(summary.directories_skipped, 1, "{format:?}");
        }
    }

    #[test]
    fn corrupted_gzip_stream_is_reported() {
        let dir = TestDir::new("corrupt-gzip");
        let archive = dir.path.join("broken.tar.gz");
        fs::write(&archive, [0x1f, 0x8b, 0x08, 0x00, 0x00]).unwrap();

        let (result, _) = run_test(&archive);

        assert!(matches!(
            result.unwrap_err(),
            TestError::Malformed { .. } | TestError::Read { .. }
        ));
    }

    #[test]
    fn tar_testing_does_not_write_files_to_disk() {
        let dir = TestDir::new("tar-no-writes");
        let archive = dir.path.join("archive.tar.zst");
        write_tar_archive(
            &archive,
            ArchiveFormat::TarZst,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let before: Vec<_> = fs::read_dir(&dir.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();

        let (result, _) = run_test(&archive);
        result.unwrap();

        let after: Vec<_> = fs::read_dir(&dir.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();

        assert_eq!(before, after);
        assert!(!dir.path.join("hello.txt").exists());
        assert!(!dir.path.join("folder").exists());
    }

    fn crc32_byte(crc: u32, byte: u8) -> u32 {
        let mut value = crc ^ u32::from(byte);
        for _ in 0..8 {
            value = if value & 1 != 0 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
        value
    }

    fn zipcrypto_encrypt(data: &[u8], crc: u32, password: &[u8]) -> Vec<u8> {
        let mut keys = [0x1234_5678_u32, 0x2345_6789_u32, 0x3456_7890_u32];
        let update = |keys: &mut [u32; 3], byte: u8| {
            keys[0] = crc32_byte(keys[0], byte);
            keys[1] = keys[1]
                .wrapping_add(keys[0] & 0xff)
                .wrapping_mul(134_775_813)
                .wrapping_add(1);
            keys[2] = crc32_byte(keys[2], (keys[1] >> 24) as u8);
        };
        let stream_byte = |keys: &[u32; 3]| -> u8 {
            let temp = (keys[2] | 2) as u16;
            ((temp.wrapping_mul(temp ^ 1)) >> 8) as u8
        };

        for &byte in password {
            update(&mut keys, byte);
        }

        let mut out = Vec::with_capacity(12 + data.len());
        let mut header = [0x5a_u8; 12];
        header[11] = (crc >> 24) as u8;
        for byte in header.into_iter().chain(data.iter().copied()) {
            let key = stream_byte(&keys);
            update(&mut keys, byte);
            out.push(byte ^ key);
        }
        out
    }

    #[test]
    fn encrypted_entry_passes_with_correct_password() {
        let dir = TestDir::new("encrypted-pass");
        let archive = dir.path.join("archive.zip");
        let data = b"top secret payload";
        let crc = crc32(data);
        let encrypted = zipcrypto_encrypt(data, crc, b"hunter2");
        write_raw_zip(
            &archive,
            &[RawEntry {
                name: "secret.txt",
                data: &encrypted,
                crc,
                method: 0,
                flags: 1,
            }],
        );

        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let summary = test_with_password(&archive, "hunter2", &cancel, &mut |event| {
            events.push(event)
        })
        .unwrap();

        assert_eq!(summary.files_checked, 1);
        assert_eq!(summary.bytes_checked, data.len() as u64);
    }

    #[test]
    fn encrypted_entry_rejects_wrong_password() {
        let dir = TestDir::new("encrypted-fail");
        let archive = dir.path.join("archive.zip");
        let data = b"top secret payload";
        let crc = crc32(data);
        let encrypted = zipcrypto_encrypt(data, crc, b"hunter2");
        write_raw_zip(
            &archive,
            &[RawEntry {
                name: "secret.txt",
                data: &encrypted,
                crc,
                method: 0,
                flags: 1,
            }],
        );

        let cancel = AtomicBool::new(false);
        let err = test_with_password(&archive, "wrong", &cancel, &mut |_| {}).unwrap_err();
        assert!(matches!(
            err,
            TestError::Encrypted { .. } | TestError::Corrupted { .. }
        ));
    }
}
