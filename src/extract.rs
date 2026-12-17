mod rar;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use zip::ZipArchive;

use crate::archive::{ArchiveFormat, open_tar_reader};

const COPY_BUFFER_SIZE: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const MAX_WARNINGS: usize = 200;

/// Limits applied before and during extraction.
#[derive(Debug, Clone)]
pub struct ExtractionLimits {
    /// Maximum number of entries (files and directories) that will be extracted.
    pub max_entries: usize,
    /// Maximum uncompressed size of any single file.
    pub max_file_bytes: u64,
    /// Maximum total uncompressed size of all selected files.
    pub max_total_bytes: u64,
    /// Whether to overwrite existing regular files at the destination.
    pub overwrite_existing: bool,
}

impl Default for ExtractionLimits {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_file_bytes: 4 * 1024 * 1024 * 1024,
            max_total_bytes: 16 * 1024 * 1024 * 1024,
            overwrite_existing: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExtractionSelection {
    All,
    Selected(HashSet<String>),
}

impl ExtractionSelection {
    fn is_empty(&self) -> bool {
        matches!(self, Self::Selected(names) if names.is_empty())
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExtractionProgress {
    pub current_file: String,
    pub processed_files: usize,
    pub extracted_files: usize,
    pub total_files: usize,
    pub bytes_written: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ExtractionSummary {
    pub files_extracted: usize,
    pub directories_created: usize,
    pub skipped_entries: usize,
    pub warnings: Vec<String>,
    pub bytes_written: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
pub enum ExtractionEvent {
    Started {
        total_files: usize,
        total_bytes: u64,
    },
    Progress(ExtractionProgress),
    Finished(ExtractionSummary),
    Failed(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ExtractionError {
    #[error("Extraction was cancelled.")]
    Cancelled,
    #[error("No archive entries were selected for extraction.")]
    NoEntriesSelected,
    #[error("Unsafe archive path rejected: {0}")]
    UnsafePath(String),
    #[error("Extraction limit exceeded: {0}")]
    LimitExceeded(String),
    #[error("Destination is not accessible: {0}")]
    Destination(String),
    #[error("Destination already exists: {0}")]
    DestinationExists(String),
    #[error("Insufficient disk space while writing {path}: {source}")]
    InsufficientSpace {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("Could not {action} {path}: {source}")]
    IoContext {
        action: String,
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("Could not read ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Could not read archive: {0}")]
    Archive(String),
}

pub struct ExtractionHandle {
    receiver: Receiver<ExtractionEvent>,
    cancel: Arc<AtomicBool>,
}

impl ExtractionHandle {
    pub fn try_recv(&self) -> Result<ExtractionEvent, TryRecvError> {
        self.receiver.try_recv()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Starts extraction on a worker thread and returns a handle for progress and cancellation.
pub fn spawn_extraction(
    archive_path: PathBuf,
    destination: PathBuf,
    selection: ExtractionSelection,
    limits: ExtractionLimits,
    password: crate::archive::ArchivePassword,
) -> ExtractionHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (sender, receiver) = mpsc::channel();

    std::thread::spawn(move || {
        let event_sender = sender.clone();
        let mut emit = move |event| {
            let _ = event_sender.send(event);
        };

        match extract_with_password(
            &archive_path,
            &password,
            &destination,
            &selection,
            &limits,
            &worker_cancel,
            &mut emit,
        ) {
            Ok(summary) => {
                let _ = sender.send(ExtractionEvent::Finished(summary));
            }
            Err(error) => {
                let _ = sender.send(ExtractionEvent::Failed(error.to_string()));
            }
        }
    });

    ExtractionHandle { receiver, cancel }
}

/// Extracts an archive synchronously. The caller is responsible for running this off the UI thread.
#[cfg(test)]
pub fn extract_archive(
    archive_path: &Path,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
) -> Result<ExtractionSummary, ExtractionError> {
    extract_with_password(
        archive_path,
        "",
        destination,
        selection,
        limits,
        cancel,
        emit,
    )
}

pub fn extract_with_password(
    archive_path: &Path,
    password: &str,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
) -> Result<ExtractionSummary, ExtractionError> {
    let format = ArchiveFormat::detect(archive_path)
        .map_err(|error| ExtractionError::Archive(error.to_string()))?;

    match format {
        ArchiveFormat::Rar => rar::extract(
            archive_path,
            password,
            destination,
            selection,
            limits,
            cancel,
            emit,
        ),
        ArchiveFormat::SevenZ => extract_7z_archive(
            archive_path,
            password,
            destination,
            selection,
            limits,
            cancel,
            emit,
        ),
        ArchiveFormat::Zip => extract_zip_archive(
            archive_path,
            password,
            destination,
            selection,
            limits,
            cancel,
            emit,
        ),
        format => extract_tar_archive(
            archive_path,
            destination,
            selection,
            limits,
            cancel,
            emit,
            format,
        ),
    }
}

fn extract_7z_archive(
    archive_path: &Path,
    password: &str,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
) -> Result<ExtractionSummary, ExtractionError> {
    if selection.is_empty() {
        return Err(ExtractionError::NoEntriesSelected);
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(ExtractionSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let root = prepare_destination(destination)?;
    let pass = if password.is_empty() {
        sevenz_rust2::Password::empty()
    } else {
        sevenz_rust2::Password::new(password)
    };
    let mut reader = match sevenz_rust2::ArchiveReader::open(archive_path, pass) {
        Ok(reader) => reader,
        Err(sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)) => {
            return Err(ExtractionError::Archive(
                "A valid password is required to decrypt this 7z archive.".to_owned(),
            ));
        }
        Err(err) => {
            return Err(ExtractionError::Archive(format!(
                "Could not open 7z archive {}: {err}",
                archive_path.display()
            )));
        }
    };

    let matcher = match selection {
        ExtractionSelection::All => SelectionMatcher::All,
        ExtractionSelection::Selected(names) => {
            let mut directory_prefixes = Vec::new();
            let mut seen_prefixes = HashSet::new();
            for file in &reader.archive().files {
                let mut name = file.name().replace('\\', "/");
                if file.is_directory() && !name.ends_with('/') {
                    name.push('/');
                }
                if names.contains(&name)
                    && file.is_directory()
                    && let Some(prefix) = normalized_match_name(&name)
                    && seen_prefixes.insert(prefix.clone())
                {
                    directory_prefixes.push(prefix);
                }
            }
            for name in names {
                if name.ends_with('/')
                    && let Some(prefix) = normalized_match_name(name)
                    && seen_prefixes.insert(prefix.clone())
                {
                    directory_prefixes.push(prefix);
                }
            }
            SelectionMatcher::Selected {
                exact: names.clone(),
                directory_prefixes,
            }
        }
    };

    let mut total_files = 0_usize;
    let mut total_bytes = 0_u64;
    let mut entry_count = 0_usize;
    let mut matched_selection = 0_usize;
    let mut seen_paths = HashSet::new();
    let mut skipped_entries = 0_usize;
    let mut warnings = Vec::new();

    for file in &reader.archive().files {
        if cancel.load(Ordering::Relaxed) {
            return Ok(ExtractionSummary {
                cancelled: true,
                ..Default::default()
            });
        }
        let mut name = file.name().replace('\\', "/");
        if name.is_empty() {
            continue;
        }
        if file.is_directory() && !name.ends_with('/') {
            name.push('/');
        }
        if !matcher.matches(&name) {
            continue;
        }
        matched_selection += 1;
        let relative_path = safe_relative_path(&name)?;
        if !seen_paths.insert(relative_path) {
            skipped_entries += 1;
            if !file.is_directory() {
                push_warning(
                    &mut warnings,
                    format!("Skipped duplicate archive path: {name}"),
                );
            }
            continue;
        }
        entry_count += 1;
        if entry_count > limits.max_entries {
            return Err(ExtractionError::LimitExceeded(format!(
                "Archive contains more than {} entries",
                limits.max_entries
            )));
        }
        if !file.is_directory() {
            if file.size() > limits.max_file_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Entry {name} is {} bytes, exceeding the {} byte per-file limit",
                    file.size(),
                    limits.max_file_bytes
                )));
            }
            total_bytes = total_bytes.checked_add(file.size()).ok_or_else(|| {
                ExtractionError::LimitExceeded("Total size overflowed".to_owned())
            })?;
            if total_bytes > limits.max_total_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Selected entries exceed the {} byte total extraction limit",
                    limits.max_total_bytes
                )));
            }
            total_files += 1;
        }
    }

    if matches!(matcher, SelectionMatcher::Selected { .. }) && matched_selection == 0 {
        return Err(ExtractionError::NoEntriesSelected);
    }

    emit(ExtractionEvent::Started {
        total_files,
        total_bytes,
    });

    let mut summary = ExtractionSummary {
        skipped_entries,
        warnings,
        ..Default::default()
    };
    let mut seen_extract_paths = HashSet::new();
    let mut bytes_written = 0_u64;
    let mut processed_files = 0_usize;
    let mut extracted_files = 0_usize;
    let mut aborted: Option<ExtractionError> = None;

    let iter_result = reader.for_each_entries(|entry, data_reader| {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            return Ok(false);
        }

        let mut name = entry.name().replace('\\', "/");
        if name.is_empty() {
            return Ok(true);
        }
        if entry.is_directory() && !name.ends_with('/') {
            name.push('/');
        }
        if !matcher.matches(&name) {
            return Ok(true);
        }

        let relative_path = match safe_relative_path(&name) {
            Ok(path) => path,
            Err(err) => {
                aborted = Some(err);
                return Ok(false);
            }
        };
        if !seen_extract_paths.insert(relative_path.clone()) {
            return Ok(true);
        }

        if entry.is_directory() {
            match ensure_directory(&root, &relative_path) {
                Ok(created) => summary.directories_created += created,
                Err(err) => {
                    aborted = Some(err);
                    return Ok(false);
                }
            }
            return Ok(true);
        }

        if let Some(parent) = relative_path.parent() {
            match ensure_directory(&root, parent) {
                Ok(created) => summary.directories_created += created,
                Err(err) => {
                    aborted = Some(err);
                    return Ok(false);
                }
            }
        }

        emit(ExtractionEvent::Progress(ExtractionProgress {
            current_file: name.clone(),
            processed_files,
            extracted_files,
            total_files,
            bytes_written,
            total_bytes,
        }));

        let final_path = root.join(&relative_path);
        if !final_path.starts_with(&root) {
            aborted = Some(ExtractionError::UnsafePath(name));
            return Ok(false);
        }

        match fs::symlink_metadata(&final_path) {
            Ok(meta) if !limits.overwrite_existing || !meta.is_file() => {
                summary.skipped_entries += 1;
                push_warning(
                    &mut summary.warnings,
                    format!("Skipped existing path: {}", relative_path.display()),
                );
                processed_files += 1;
                return Ok(true);
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => {
                aborted = Some(io_error("inspect destination", &final_path, err));
                return Ok(false);
            }
        }

        let Some(parent) = final_path.parent() else {
            aborted = Some(ExtractionError::UnsafePath(name));
            return Ok(false);
        };
        let (temp_path, mut temp_file) = match create_temp_file(parent) {
            Ok(pair) => pair,
            Err(err) => {
                aborted = Some(err);
                return Ok(false);
            }
        };
        let mut temp_guard = TempFileGuard::new(temp_path.clone());

        let remaining_total = limits.max_total_bytes.saturating_sub(bytes_written);
        let max_bytes = limits.max_file_bytes.min(remaining_total);
        let mut last_emit = Instant::now();
        let mut on_progress = |bytes_so_far: u64| {
            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                emit(ExtractionEvent::Progress(ExtractionProgress {
                    current_file: name.clone(),
                    processed_files,
                    extracted_files,
                    total_files,
                    bytes_written: bytes_written.saturating_add(bytes_so_far),
                    total_bytes,
                }));
                last_emit = Instant::now();
            }
        };

        let copied = match copy_limited(
            data_reader,
            &mut temp_file,
            max_bytes,
            cancel,
            archive_path,
            &temp_path,
            &mut on_progress,
        ) {
            Ok(bytes) => bytes,
            Err(ExtractionError::Cancelled) => {
                summary.cancelled = true;
                return Ok(false);
            }
            Err(err) => {
                aborted = Some(err);
                return Ok(false);
            }
        };

        if let Err(err) = temp_file.sync_all() {
            aborted = Some(io_error("flush temporary file", &temp_path, err));
            return Ok(false);
        }
        drop(temp_file);

        match commit_temp_file_with_policy(
            &temp_path,
            &final_path,
            cancel,
            limits.overwrite_existing,
        ) {
            Ok(()) => {
                temp_guard.disarm();
                bytes_written = bytes_written.saturating_add(copied);
                extracted_files += 1;
            }
            Err(ExtractionError::DestinationExists(_)) => {
                summary.skipped_entries += 1;
                push_warning(
                    &mut summary.warnings,
                    format!("Skipped existing path: {}", relative_path.display()),
                );
            }
            Err(ExtractionError::Cancelled) => {
                summary.cancelled = true;
                return Ok(false);
            }
            Err(err) => {
                aborted = Some(err);
                return Ok(false);
            }
        }

        processed_files += 1;
        emit(ExtractionEvent::Progress(ExtractionProgress {
            current_file: name,
            processed_files,
            extracted_files,
            total_files,
            bytes_written,
            total_bytes,
        }));
        Ok(true)
    });

    if let Some(err) = aborted {
        return Err(err);
    }
    match iter_result {
        Ok(_) => {}
        Err(sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)) => {
            return Err(ExtractionError::Archive(
                "Incorrect password for 7z archive.".to_owned(),
            ));
        }
        Err(err) => {
            return Err(ExtractionError::Archive(format!(
                "Could not extract 7z archive: {err}"
            )));
        }
    }

    summary.files_extracted = extracted_files;
    summary.bytes_written = bytes_written;
    Ok(summary)
}

fn extract_zip_archive(
    archive_path: &Path,
    password: &str,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
) -> Result<ExtractionSummary, ExtractionError> {
    if selection.is_empty() {
        return Err(ExtractionError::NoEntriesSelected);
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(ExtractionSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let root = prepare_destination(destination)?;
    let archive_file =
        File::open(archive_path).map_err(|error| io_error("open archive", archive_path, error))?;
    let mut archive = ZipArchive::new(archive_file)?;
    let matcher = match build_selection_matcher(&mut archive, selection, cancel) {
        Ok(matcher) => matcher,
        Err(ExtractionError::Cancelled) => {
            return Ok(ExtractionSummary {
                cancelled: true,
                ..Default::default()
            });
        }
        Err(error) => return Err(error),
    };
    let plan = match plan_entries(&mut archive, &matcher, password, limits, cancel) {
        Ok(plan) => plan,
        Err(ExtractionError::Cancelled) => {
            return Ok(ExtractionSummary {
                cancelled: true,
                ..Default::default()
            });
        }
        Err(error) => return Err(error),
    };

    emit(ExtractionEvent::Started {
        total_files: plan.total_files,
        total_bytes: plan.total_bytes,
    });

    let mut summary = ExtractionSummary {
        skipped_entries: plan.skipped_entries,
        warnings: plan.warnings,
        ..Default::default()
    };
    let mut bytes_written = 0_u64;
    let mut processed_files = 0_usize;
    let mut extracted_files = 0_usize;

    for planned in &plan.entries {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }

        match planned.kind {
            PlannedKind::Directory => {
                let created = ensure_directory(&root, &planned.relative_path)?;
                summary.directories_created += created;
            }
            PlannedKind::File => {
                if let Some(parent) = planned.relative_path.parent() {
                    let created = ensure_directory(&root, parent)?;
                    summary.directories_created += created;
                }

                let current_file = planned.display_name.clone();
                emit(ExtractionEvent::Progress(ExtractionProgress {
                    current_file: current_file.clone(),
                    processed_files,
                    extracted_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                }));

                let outcome = {
                    let mut last_emit = Instant::now();
                    let mut on_progress = |bytes_so_far: u64| {
                        if last_emit.elapsed() >= PROGRESS_INTERVAL {
                            emit(ExtractionEvent::Progress(ExtractionProgress {
                                current_file: current_file.clone(),
                                processed_files,
                                extracted_files,
                                total_files: plan.total_files,
                                bytes_written: bytes_written.saturating_add(bytes_so_far),
                                total_bytes: plan.total_bytes,
                            }));
                            last_emit = Instant::now();
                        }
                    };

                    extract_file(
                        &mut archive,
                        planned,
                        password,
                        &root,
                        archive_path,
                        limits,
                        cancel,
                        bytes_written,
                        &mut on_progress,
                    )
                };

                match outcome {
                    Ok(FileOutcome::Extracted(file_bytes)) => {
                        bytes_written = bytes_written.saturating_add(file_bytes);
                        extracted_files += 1;
                    }
                    Ok(FileOutcome::Skipped(warning)) => {
                        summary.skipped_entries += 1;
                        push_warning(&mut summary.warnings, warning);
                    }
                    Err(ExtractionError::Cancelled) => {
                        summary.cancelled = true;
                        break;
                    }
                    Err(error) => return Err(error),
                }

                processed_files += 1;
                emit(ExtractionEvent::Progress(ExtractionProgress {
                    current_file,
                    processed_files,
                    extracted_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                }));
            }
        }
    }

    summary.files_extracted = extracted_files;
    summary.bytes_written = bytes_written;
    Ok(summary)
}

#[derive(Debug)]
struct TarPlan {
    entries: Vec<TarPlannedEntry>,
    total_files: usize,
    total_bytes: u64,
    skipped_entries: usize,
    warnings: Vec<String>,
}

#[derive(Debug)]
struct TarPlannedEntry {
    ordinal: usize,
    relative_path: PathBuf,
    display_name: String,
    kind: PlannedKind,
}

fn extract_tar_archive(
    archive_path: &Path,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
    format: ArchiveFormat,
) -> Result<ExtractionSummary, ExtractionError> {
    if selection.is_empty() {
        return Err(ExtractionError::NoEntriesSelected);
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(ExtractionSummary {
            cancelled: true,
            ..Default::default()
        });
    }

    let root = prepare_destination(destination)?;
    let matcher = match build_tar_selection_matcher(archive_path, format, selection, cancel) {
        Ok(matcher) => matcher,
        Err(ExtractionError::Cancelled) => {
            return Ok(ExtractionSummary {
                cancelled: true,
                ..Default::default()
            });
        }
        Err(error) => return Err(error),
    };
    let plan = match plan_tar_entries(archive_path, format, &matcher, limits, cancel) {
        Ok(plan) => plan,
        Err(ExtractionError::Cancelled) => {
            return Ok(ExtractionSummary {
                cancelled: true,
                ..Default::default()
            });
        }
        Err(error) => return Err(error),
    };

    emit(ExtractionEvent::Started {
        total_files: plan.total_files,
        total_bytes: plan.total_bytes,
    });

    let mut summary = ExtractionSummary {
        skipped_entries: plan.skipped_entries,
        warnings: plan.warnings,
        ..Default::default()
    };
    let mut bytes_written = 0_u64;
    let mut processed_files = 0_usize;
    let mut extracted_files = 0_usize;

    let reader = open_tar_reader(archive_path, format).map_err(archive_error)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_error)?;
    let mut planned_iter = plan.entries.iter().peekable();
    let mut ordinal = 0_usize;

    for entry in entries {
        let mut entry = entry.map_err(archive_error)?;
        let planned = match planned_iter.peek() {
            Some(planned) if planned.ordinal == ordinal => planned_iter.next().unwrap(),
            _ => {
                ordinal += 1;
                continue;
            }
        };
        ordinal += 1;

        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }

        match planned.kind {
            PlannedKind::Directory => {
                let created = ensure_directory(&root, &planned.relative_path)?;
                summary.directories_created += created;
            }
            PlannedKind::File => {
                if let Some(parent) = planned.relative_path.parent() {
                    let created = ensure_directory(&root, parent)?;
                    summary.directories_created += created;
                }

                let current_file = planned.display_name.clone();
                emit(ExtractionEvent::Progress(ExtractionProgress {
                    current_file: current_file.clone(),
                    processed_files,
                    extracted_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                }));

                let outcome = {
                    let mut last_emit = Instant::now();
                    let mut on_progress = |bytes_so_far: u64| {
                        if last_emit.elapsed() >= PROGRESS_INTERVAL {
                            emit(ExtractionEvent::Progress(ExtractionProgress {
                                current_file: current_file.clone(),
                                processed_files,
                                extracted_files,
                                total_files: plan.total_files,
                                bytes_written: bytes_written.saturating_add(bytes_so_far),
                                total_bytes: plan.total_bytes,
                            }));
                            last_emit = Instant::now();
                        }
                    };

                    extract_tar_file(
                        &mut entry,
                        planned,
                        &root,
                        archive_path,
                        limits,
                        cancel,
                        bytes_written,
                        &mut on_progress,
                    )
                };

                match outcome {
                    Ok(FileOutcome::Extracted(file_bytes)) => {
                        bytes_written = bytes_written.saturating_add(file_bytes);
                        extracted_files += 1;
                    }
                    Ok(FileOutcome::Skipped(warning)) => {
                        summary.skipped_entries += 1;
                        push_warning(&mut summary.warnings, warning);
                    }
                    Err(ExtractionError::Cancelled) => {
                        summary.cancelled = true;
                        break;
                    }
                    Err(error) => return Err(error),
                }

                processed_files += 1;
                emit(ExtractionEvent::Progress(ExtractionProgress {
                    current_file,
                    processed_files,
                    extracted_files,
                    total_files: plan.total_files,
                    bytes_written,
                    total_bytes: plan.total_bytes,
                }));
            }
        }
    }

    summary.files_extracted = extracted_files;
    summary.bytes_written = bytes_written;
    Ok(summary)
}

fn build_tar_selection_matcher(
    archive_path: &Path,
    format: ArchiveFormat,
    selection: &ExtractionSelection,
    cancel: &AtomicBool,
) -> Result<SelectionMatcher, ExtractionError> {
    let ExtractionSelection::Selected(names) = selection else {
        return Ok(SelectionMatcher::All);
    };

    let mut directory_prefixes = Vec::new();
    let mut seen_prefixes = HashSet::new();
    let reader = open_tar_reader(archive_path, format).map_err(archive_error)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_error)?;

    for entry in entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractionError::Cancelled);
        }
        let entry = entry.map_err(archive_error)?;
        if !entry.header().entry_type().is_dir() {
            continue;
        }

        let mut name = entry
            .path()
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if !name.ends_with('/') {
            name.push('/');
        }
        if !names.contains(&name) {
            continue;
        }
        if let Some(prefix) = normalized_match_name(&name)
            && seen_prefixes.insert(prefix.clone())
        {
            directory_prefixes.push(prefix);
        }
    }

    // A selected folder name may not exist as an explicit directory entry
    // (many TAR writers only store file paths). Treat the selection itself as
    // a prefix so recursive extraction still works.
    for name in names {
        if !name.ends_with('/') {
            continue;
        }
        if let Some(prefix) = normalized_match_name(name)
            && seen_prefixes.insert(prefix.clone())
        {
            directory_prefixes.push(prefix);
        }
    }

    Ok(SelectionMatcher::Selected {
        exact: names.clone(),
        directory_prefixes,
    })
}

fn plan_tar_entries(
    archive_path: &Path,
    format: ArchiveFormat,
    matcher: &SelectionMatcher,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
) -> Result<TarPlan, ExtractionError> {
    let mut plan = TarPlan {
        entries: Vec::new(),
        total_files: 0,
        total_bytes: 0,
        skipped_entries: 0,
        warnings: Vec::new(),
    };
    let mut seen_paths = HashSet::new();
    let mut matched_selection = 0_usize;

    let reader = open_tar_reader(archive_path, format).map_err(archive_error)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_error)?;

    for (ordinal, entry) in entries.enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractionError::Cancelled);
        }
        let entry = entry.map_err(archive_error)?;

        let entry_type = entry.header().entry_type();
        let is_dir = entry_type.is_dir();
        let mut name = entry
            .path()
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if is_dir && !name.ends_with('/') {
            name.push('/');
        }

        if !matcher.matches(&name) {
            continue;
        }
        matched_selection += 1;

        if !is_dir && !entry_type.is_file() {
            plan.skipped_entries += 1;
            push_warning(
                &mut plan.warnings,
                format!("Skipped non-regular entry: {name}"),
            );
            continue;
        }

        let relative_path = safe_relative_path(&name)?;
        if !seen_paths.insert(relative_path.clone()) {
            plan.skipped_entries += 1;
            if !is_dir {
                push_warning(
                    &mut plan.warnings,
                    format!("Skipped duplicate archive path: {name}"),
                );
            }
            continue;
        }

        if plan.entries.len() >= limits.max_entries {
            return Err(ExtractionError::LimitExceeded(format!(
                "Archive contains more than {} entries",
                limits.max_entries
            )));
        }

        if is_dir {
            plan.entries.push(TarPlannedEntry {
                ordinal,
                relative_path,
                display_name: name,
                kind: PlannedKind::Directory,
            });
        } else {
            let size = entry.header().size().unwrap_or(0);
            if size > limits.max_file_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Entry {name} is {size} bytes, exceeding the {} byte per-file limit",
                    limits.max_file_bytes
                )));
            }

            plan.total_bytes = plan.total_bytes.checked_add(size).ok_or_else(|| {
                ExtractionError::LimitExceeded("Total size overflowed".to_owned())
            })?;
            if plan.total_bytes > limits.max_total_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Selected entries exceed the {} byte total extraction limit",
                    limits.max_total_bytes
                )));
            }

            plan.total_files += 1;
            plan.entries.push(TarPlannedEntry {
                ordinal,
                relative_path,
                display_name: name,
                kind: PlannedKind::File,
            });
        }
    }

    if matches!(matcher, SelectionMatcher::Selected { .. }) && matched_selection == 0 {
        return Err(ExtractionError::NoEntriesSelected);
    }

    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn extract_tar_file<R: Read>(
    entry: &mut R,
    planned: &TarPlannedEntry,
    root: &Path,
    archive_path: &Path,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    already_written: u64,
    on_progress: &mut dyn FnMut(u64),
) -> Result<FileOutcome, ExtractionError> {
    let final_path = root.join(&planned.relative_path);
    if !final_path.starts_with(root) {
        return Err(ExtractionError::UnsafePath(planned.display_name.clone()));
    }

    match fs::symlink_metadata(&final_path) {
        Ok(meta) if !limits.overwrite_existing || !meta.is_file() => {
            return Ok(FileOutcome::Skipped(format!(
                "Skipped existing path: {}",
                planned.relative_path.display()
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("inspect destination", &final_path, error)),
    }

    let parent = final_path
        .parent()
        .ok_or_else(|| ExtractionError::UnsafePath(planned.display_name.clone()))?;
    let (temp_path, mut temp_file) = create_temp_file(parent)?;
    let mut temp_guard = TempFileGuard::new(temp_path.clone());

    let remaining_total = limits.max_total_bytes.saturating_sub(already_written);
    let max_bytes = limits.max_file_bytes.min(remaining_total);
    let mut progress = |bytes: u64| on_progress(bytes);
    let bytes = copy_limited(
        entry,
        &mut temp_file,
        max_bytes,
        cancel,
        archive_path,
        &temp_path,
        &mut progress,
    )?;

    temp_file
        .sync_all()
        .map_err(|error| io_error("flush temporary file", &temp_path, error))?;
    drop(temp_file);

    match commit_temp_file_with_policy(&temp_path, &final_path, cancel, limits.overwrite_existing) {
        Ok(()) => {
            temp_guard.disarm();
            Ok(FileOutcome::Extracted(bytes))
        }
        Err(ExtractionError::DestinationExists(_)) => Ok(FileOutcome::Skipped(format!(
            "Skipped existing path: {}",
            planned.relative_path.display()
        ))),
        Err(error) => Err(error),
    }
}

fn archive_error(error: impl std::fmt::Display) -> ExtractionError {
    ExtractionError::Archive(error.to_string())
}

#[derive(Debug)]
struct ExtractionPlan {
    entries: Vec<PlannedEntry>,
    total_files: usize,
    total_bytes: u64,
    skipped_entries: usize,
    warnings: Vec<String>,
}

#[derive(Debug)]
struct PlannedEntry {
    index: usize,
    relative_path: PathBuf,
    display_name: String,
    kind: PlannedKind,
    encrypted: bool,
}

#[derive(Debug)]
enum PlannedKind {
    Directory,
    File,
}

#[derive(Debug)]
enum FileOutcome {
    Extracted(u64),
    Skipped(String),
}

enum SelectionMatcher {
    All,
    Selected {
        exact: HashSet<String>,
        directory_prefixes: Vec<String>,
    },
}

impl SelectionMatcher {
    fn matches(&self, name: &str) -> bool {
        let Self::Selected {
            exact,
            directory_prefixes,
        } = self
        else {
            return true;
        };

        if exact.contains(name) {
            return true;
        }
        if directory_prefixes.is_empty() {
            return false;
        }

        let normalized = normalized_match_name(name);
        if let Some(normalized) = normalized.as_deref()
            && directory_prefixes
                .iter()
                .any(|prefix| is_same_or_descendant(normalized, prefix))
        {
            return true;
        }

        // An unsafe path cannot be normalized strictly. If its lenient form is
        // under a selected directory, include it so `safe_relative_path` can
        // reject it instead of silently skipping a traversal attempt.
        lenient_match_name(name).is_some_and(|candidate| {
            directory_prefixes
                .iter()
                .any(|prefix| is_same_or_descendant(&candidate, prefix))
        })
    }
}

fn build_selection_matcher(
    archive: &mut ZipArchive<File>,
    selection: &ExtractionSelection,
    cancel: &AtomicBool,
) -> Result<SelectionMatcher, ExtractionError> {
    let ExtractionSelection::Selected(names) = selection else {
        return Ok(SelectionMatcher::All);
    };

    let mut directory_prefixes = Vec::new();
    let mut seen_prefixes = HashSet::new();

    for index in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractionError::Cancelled);
        }

        let entry = archive.by_index_raw(index)?;
        if !names.contains(entry.name()) || !entry.is_dir() || entry.is_symlink() {
            continue;
        }

        if let Some(prefix) = normalized_match_name(entry.name())
            && seen_prefixes.insert(prefix.clone())
        {
            directory_prefixes.push(prefix);
        }
    }

    // Treat explicitly selected folder names as prefixes even when the
    // archive omits a directory entry for them.
    for name in names {
        if !name.ends_with('/') {
            continue;
        }
        if let Some(prefix) = normalized_match_name(name)
            && seen_prefixes.insert(prefix.clone())
        {
            directory_prefixes.push(prefix);
        }
    }

    Ok(SelectionMatcher::Selected {
        exact: names.clone(),
        directory_prefixes,
    })
}

fn plan_entries(
    archive: &mut ZipArchive<File>,
    matcher: &SelectionMatcher,
    password: &str,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
) -> Result<ExtractionPlan, ExtractionError> {
    let mut plan = ExtractionPlan {
        entries: Vec::new(),
        total_files: 0,
        total_bytes: 0,
        skipped_entries: 0,
        warnings: Vec::new(),
    };
    let mut seen_paths = HashSet::new();
    let mut matched_selection = 0_usize;

    for index in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractionError::Cancelled);
        }

        let (name, is_symlink, encrypted, is_dir, size) = {
            let entry = archive.by_index_raw(index)?;
            (
                entry.name().to_owned(),
                entry.is_symlink(),
                entry.encrypted(),
                entry.is_dir(),
                entry.size(),
            )
        };

        if !matcher.matches(&name) {
            continue;
        }
        matched_selection += 1;

        if is_symlink {
            plan.skipped_entries += 1;
            push_warning(&mut plan.warnings, format!("Skipped symbolic link: {name}"));
            continue;
        }

        if encrypted && password.is_empty() {
            plan.skipped_entries += 1;
            push_warning(
                &mut plan.warnings,
                format!("Skipped encrypted entry: {name}"),
            );
            continue;
        }

        let relative_path = safe_relative_path(&name)?;
        if !seen_paths.insert(relative_path.clone()) {
            plan.skipped_entries += 1;
            if !is_dir {
                push_warning(
                    &mut plan.warnings,
                    format!("Skipped duplicate archive path: {name}"),
                );
            }
            continue;
        }

        if plan.entries.len() >= limits.max_entries {
            return Err(ExtractionError::LimitExceeded(format!(
                "Archive contains more than {} entries",
                limits.max_entries
            )));
        }

        if is_dir {
            plan.entries.push(PlannedEntry {
                index,
                relative_path,
                display_name: name,
                kind: PlannedKind::Directory,
                encrypted,
            });
        } else {
            if size > limits.max_file_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Entry {name} is {size} bytes, exceeding the {} byte per-file limit",
                    limits.max_file_bytes
                )));
            }

            plan.total_bytes = plan.total_bytes.checked_add(size).ok_or_else(|| {
                ExtractionError::LimitExceeded("Total size overflowed".to_owned())
            })?;
            if plan.total_bytes > limits.max_total_bytes {
                return Err(ExtractionError::LimitExceeded(format!(
                    "Selected entries exceed the {} byte total extraction limit",
                    limits.max_total_bytes
                )));
            }

            plan.total_files += 1;
            plan.entries.push(PlannedEntry {
                index,
                relative_path,
                display_name: name,
                kind: PlannedKind::File,
                encrypted,
            });
        }
    }

    if matches!(matcher, SelectionMatcher::Selected { .. }) && matched_selection == 0 {
        return Err(ExtractionError::NoEntriesSelected);
    }

    Ok(plan)
}

fn prepare_destination(destination: &Path) -> Result<PathBuf, ExtractionError> {
    if destination.as_os_str().is_empty() {
        return Err(ExtractionError::Destination(
            "No destination directory was selected.".to_owned(),
        ));
    }

    fs::create_dir_all(destination)
        .map_err(|error| io_error("create destination directory", destination, error))?;
    let root = fs::canonicalize(destination)
        .map_err(|error| io_error("resolve destination directory", destination, error))?;
    let metadata = fs::metadata(&root)
        .map_err(|error| io_error("inspect destination directory", &root, error))?;
    if !metadata.is_dir() {
        return Err(ExtractionError::Destination(format!(
            "{} is not a directory",
            destination.display()
        )));
    }
    Ok(root)
}

fn normalized_relative_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }

    // ZIP entry names use '/' but some tools write '\\'. Treat both as separators
    // so traversal checks behave consistently across platforms.
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return None;
    }

    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return None;
    }

    let mut relative = PathBuf::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return None;
            }
        }
    }

    if relative.as_os_str().is_empty() {
        None
    } else {
        Some(relative)
    }
}

fn safe_relative_path(name: &str) -> Result<PathBuf, ExtractionError> {
    normalized_relative_path(name).ok_or_else(|| ExtractionError::UnsafePath(name.to_owned()))
}

fn normalized_match_name(name: &str) -> Option<String> {
    normalized_relative_path(name).map(|path| path.to_string_lossy().replace('\\', "/"))
}

/// Lenient normalization used only to decide whether a potentially unsafe
/// entry belongs to a selected directory. It keeps `..` components so the
/// caller can still run the strict validator and reject the entry.
fn lenient_match_name(name: &str) -> Option<String> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }

    let normalized = name.replace('\\', "/");
    let normalized = strip_drive_prefix(&normalized);
    let parts: Vec<&str> = normalized
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn strip_drive_prefix(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        &name[2..]
    } else {
        name
    }
}

fn is_same_or_descendant(candidate: &str, prefix: &str) -> bool {
    candidate == prefix
        || (candidate.len() > prefix.len()
            && candidate.starts_with(prefix)
            && candidate.as_bytes().get(prefix.len()) == Some(&b'/'))
}

fn ensure_directory(root: &Path, relative_dir: &Path) -> Result<usize, ExtractionError> {
    let mut current = root.to_path_buf();
    let mut created = 0_usize;

    for component in relative_dir.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        current.push(name);

        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(ExtractionError::UnsafePath(format!(
                        "Refusing to follow symbolic link: {}",
                        current.display()
                    )));
                }
                if !metadata.is_dir() {
                    return Err(ExtractionError::IoContext {
                        action: "create directory".to_owned(),
                        path: current.display().to_string(),
                        source: io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            "path exists and is not a directory",
                        ),
                    });
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)
                    .map_err(|error| io_error("create directory", &current, error))?;
                let metadata = fs::symlink_metadata(&current)
                    .map_err(|error| io_error("inspect directory", &current, error))?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(ExtractionError::UnsafePath(format!(
                        "Refusing to use unsafe directory: {}",
                        current.display()
                    )));
                }
                created += 1;
            }
            Err(error) => return Err(io_error("inspect directory", &current, error)),
        }
    }

    Ok(created)
}

#[allow(clippy::too_many_arguments)]
fn extract_file(
    archive: &mut ZipArchive<File>,
    planned: &PlannedEntry,
    password: &str,
    root: &Path,
    archive_path: &Path,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    already_written: u64,
    on_progress: &mut dyn FnMut(u64),
) -> Result<FileOutcome, ExtractionError> {
    let final_path = root.join(&planned.relative_path);
    if !final_path.starts_with(root) {
        return Err(ExtractionError::UnsafePath(planned.display_name.clone()));
    }

    match fs::symlink_metadata(&final_path) {
        Ok(meta) if !limits.overwrite_existing || !meta.is_file() => {
            return Ok(FileOutcome::Skipped(format!(
                "Skipped existing path: {}",
                planned.relative_path.display()
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("inspect destination", &final_path, error)),
    }

    let parent = final_path
        .parent()
        .ok_or_else(|| ExtractionError::UnsafePath(planned.display_name.clone()))?;
    let (temp_path, mut temp_file) = create_temp_file(parent)?;
    let mut temp_guard = TempFileGuard::new(temp_path.clone());

    let remaining_total = limits.max_total_bytes.saturating_sub(already_written);
    let max_bytes = limits.max_file_bytes.min(remaining_total);
    let mut entry = if planned.encrypted {
        match archive.by_index_decrypt(planned.index, password.as_bytes()) {
            Ok(entry) => entry,
            Err(zip::result::ZipError::InvalidPassword) => {
                return Err(ExtractionError::Archive(format!(
                    "Incorrect password for encrypted ZIP entry '{}'.",
                    planned.display_name
                )));
            }
            Err(zip::result::ZipError::UnsupportedArchive(msg)) => {
                return Err(ExtractionError::Archive(format!(
                    "Cannot decrypt '{}': {msg}",
                    planned.display_name
                )));
            }
            Err(error) => return Err(ExtractionError::Zip(error)),
        }
    } else {
        archive.by_index(planned.index)?
    };
    let bytes = copy_limited(
        &mut entry,
        &mut temp_file,
        max_bytes,
        cancel,
        archive_path,
        &temp_path,
        on_progress,
    )?;

    temp_file
        .sync_all()
        .map_err(|error| io_error("flush temporary file", &temp_path, error))?;
    drop(temp_file);

    match commit_temp_file_with_policy(&temp_path, &final_path, cancel, limits.overwrite_existing) {
        Ok(()) => {
            temp_guard.disarm();
            Ok(FileOutcome::Extracted(bytes))
        }
        Err(ExtractionError::DestinationExists(_)) => Ok(FileOutcome::Skipped(format!(
            "Skipped existing path: {}",
            planned.relative_path.display()
        ))),
        Err(error) => Err(error),
    }
}

fn copy_limited<R: Read + ?Sized, W: Write>(
    reader: &mut R,
    writer: &mut W,
    max_bytes: u64,
    cancel: &AtomicBool,
    archive_path: &Path,
    output_path: &Path,
    mut on_progress: impl FnMut(u64),
) -> Result<u64, ExtractionError> {
    let mut buffer = [0_u8; COPY_BUFFER_SIZE];
    let mut written = 0_u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExtractionError::Cancelled);
        }

        let read = reader
            .read(&mut buffer)
            .map_err(|error| io_error("read archive entry", archive_path, error))?;
        if read == 0 {
            break;
        }

        written = written
            .checked_add(read as u64)
            .ok_or_else(|| ExtractionError::LimitExceeded("Entry size overflowed".to_owned()))?;
        if written > max_bytes {
            return Err(ExtractionError::LimitExceeded(format!(
                "{} exceeds the configured extraction limit",
                output_path.display()
            )));
        }

        writer
            .write_all(&buffer[..read])
            .map_err(|error| io_error("write extracted file", output_path, error))?;
        on_progress(written);
    }

    Ok(written)
}

fn create_temp_file(directory: &Path) -> Result<(PathBuf, File), ExtractionError> {
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    for _ in 0..64 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(".craftpack-part-{}-{counter}", std::process::id()));

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(io_error("create temporary file", &path, error)),
        }
    }

    Err(ExtractionError::IoContext {
        action: "create temporary file".to_owned(),
        path: directory.display().to_string(),
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a unique temporary file name",
        ),
    })
}

fn commit_temp_file_with_policy(
    temp_path: &Path,
    final_path: &Path,
    cancel: &AtomicBool,
    overwrite_existing: bool,
) -> Result<(), ExtractionError> {
    if !overwrite_existing {
        return commit_temp_file(temp_path, final_path, cancel);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(ExtractionError::Cancelled);
    }
    if let Ok(meta) = fs::symlink_metadata(final_path)
        && !meta.is_file()
    {
        return Err(ExtractionError::DestinationExists(
            final_path.display().to_string(),
        ));
    }
    fs::rename(temp_path, final_path)
        .map_err(|error| io_error("overwrite extracted file", final_path, error))
}

fn commit_temp_file(
    temp_path: &Path,
    final_path: &Path,
    cancel: &AtomicBool,
) -> Result<(), ExtractionError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ExtractionError::Cancelled);
    }

    match fs::hard_link(temp_path, final_path) {
        Ok(()) => {
            let _ = fs::remove_file(temp_path);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(
            ExtractionError::DestinationExists(final_path.display().to_string()),
        ),
        Err(_) => {
            // Some filesystems do not support hard links. Fall back to a
            // create-new copy so we still never overwrite an existing file.
            let mut destination = match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(final_path)
            {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(ExtractionError::DestinationExists(
                        final_path.display().to_string(),
                    ));
                }
                Err(error) => {
                    return Err(io_error("create extracted file", final_path, error));
                }
            };

            let mut final_guard = TempFileGuard::new(final_path.to_path_buf());
            let result = (|| {
                let mut source = File::open(temp_path)
                    .map_err(|error| io_error("open temporary file", temp_path, error))?;
                copy_limited(
                    &mut source,
                    &mut destination,
                    u64::MAX,
                    cancel,
                    temp_path,
                    final_path,
                    |_| {},
                )?;
                destination
                    .sync_all()
                    .map_err(|error| io_error("flush extracted file", final_path, error))?;
                Ok(())
            })();

            if result.is_ok() {
                final_guard.disarm();
                let _ = fs::remove_file(temp_path);
            }
            result
        }
    }
}

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn io_error(action: &str, path: &Path, source: io::Error) -> ExtractionError {
    let path = path.display().to_string();
    if source.kind() == io::ErrorKind::StorageFull {
        ExtractionError::InsufficientSpace { path, source }
    } else {
        ExtractionError::IoContext {
            action: action.to_owned(),
            path,
            source,
        }
    }
}

fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(warning);
    } else if warnings.len() == MAX_WARNINGS {
        warnings.push("Additional warnings were omitted.".to_owned());
    }
}

#[cfg(test)]
mod tests {
    mod rar_tests;
    use super::*;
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
                "craftpack-extract-test-{}-{label}-{counter}",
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

    /// Writes a small stored-method ZIP by hand. The public `ZipWriter` API
    /// rejects duplicate names and masks the Unix file-type bits, so tests for
    /// those cases need direct control over the central directory.
    fn write_raw_zip(path: &Path, entries: &[(&str, &[u8], u32)]) {
        let mut file_bytes = Vec::new();
        let mut central_directory = Vec::new();

        for (name, data, external_attributes) in entries {
            let name_bytes = name.as_bytes();
            let crc = crc32(data);
            let local_offset = file_bytes.len() as u32;

            file_bytes.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            file_bytes.extend_from_slice(&20_u16.to_le_bytes());
            file_bytes.extend_from_slice(&0x0800_u16.to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(&crc.to_le_bytes());
            file_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            file_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            file_bytes.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            file_bytes.extend_from_slice(&0_u16.to_le_bytes());
            file_bytes.extend_from_slice(name_bytes);
            file_bytes.extend_from_slice(data);

            central_directory.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central_directory.extend_from_slice(&0x0314_u16.to_le_bytes());
            central_directory.extend_from_slice(&20_u16.to_le_bytes());
            central_directory.extend_from_slice(&0x0800_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&crc.to_le_bytes());
            central_directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central_directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central_directory.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&0_u16.to_le_bytes());
            central_directory.extend_from_slice(&external_attributes.to_le_bytes());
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

    fn run_extract(
        archive: &Path,
        destination: &Path,
        selection: ExtractionSelection,
        limits: ExtractionLimits,
    ) -> Result<ExtractionSummary, ExtractionError> {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        extract_archive(
            archive,
            destination,
            &selection,
            &limits,
            &cancel,
            &mut |event| events.push(event),
        )
    }

    fn run_extract_with_events(
        archive: &Path,
        destination: &Path,
        selection: ExtractionSelection,
    ) -> (
        Result<ExtractionSummary, ExtractionError>,
        Vec<ExtractionEvent>,
    ) {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let result = extract_archive(
            archive,
            destination,
            &selection,
            &ExtractionLimits::default(),
            &cancel,
            &mut |event| events.push(event),
        );
        (result, events)
    }

    #[test]
    fn extracts_all_files_and_nested_directories() {
        let dir = TestDir::new("normal");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let destination = dir.path.join("out");
        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(summary.skipped_entries, 0);
        assert_eq!(fs::read(destination.join("hello.txt")).unwrap(), b"hello");
        assert_eq!(
            fs::read(destination.join("folder/nested.txt")).unwrap(),
            b"nested"
        );
    }

    #[test]
    fn extracts_only_selected_files() {
        let dir = TestDir::new("selected");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[
                ("one.txt", b"one"),
                ("two.txt", b"two"),
                ("three.txt", b"three"),
            ],
        );

        let destination = dir.path.join("out");
        let selection = ExtractionSelection::Selected(HashSet::from([
            "one.txt".to_owned(),
            "three.txt".to_owned(),
        ]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(fs::read(destination.join("one.txt")).unwrap(), b"one");
        assert_eq!(fs::read(destination.join("three.txt")).unwrap(), b"three");
        assert!(!destination.join("two.txt").exists());
    }

    #[test]
    fn extracts_selected_folder_with_files() {
        let dir = TestDir::new("selected-folder");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &["Music/Climber Playlist/"],
            &[
                ("Music/Climber Playlist/song1.mp3", b"one"),
                ("Music/Climber Playlist/song2.mp3", b"two"),
                ("Music/Other Playlist/song.mp3", b"other"),
                ("Music/song.mp3", b"root"),
            ],
        );

        let destination = dir.path.join("out");
        let selection =
            ExtractionSelection::Selected(HashSet::from(["Music/Climber Playlist/".to_owned()]));
        let (result, events) = run_extract_with_events(&archive, &destination, selection);
        let summary = result.unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(summary.skipped_entries, 0);
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/song1.mp3")).unwrap(),
            b"one"
        );
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/song2.mp3")).unwrap(),
            b"two"
        );
        assert!(!destination.join("Music/Other Playlist").exists());
        assert!(!destination.join("Music/song.mp3").exists());

        let started = events.iter().find_map(|event| match event {
            ExtractionEvent::Started {
                total_files,
                total_bytes,
            } => Some((*total_files, *total_bytes)),
            _ => None,
        });
        assert_eq!(started, Some((2, 6)));
    }

    #[test]
    fn extracts_selected_folder_recursively() {
        let dir = TestDir::new("selected-folder-recursive");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &[
                "Music/Climber Playlist/",
                "Music/Climber Playlist/Albums/",
                "Music/Other Playlist/",
            ],
            &[
                ("Music/Climber Playlist/song1.mp3", b"one"),
                ("Music/Climber Playlist/Albums/album1.mp3", b"album"),
                ("Music/Climber Playlist/Implicit/deep.txt", b"deep"),
                ("Music/Other Playlist/song.mp3", b"other"),
            ],
        );

        let destination = dir.path.join("out");
        let selection =
            ExtractionSelection::Selected(HashSet::from(["Music/Climber Playlist/".to_owned()]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 3);
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/song1.mp3")).unwrap(),
            b"one"
        );
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/Albums/album1.mp3")).unwrap(),
            b"album"
        );
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/Implicit/deep.txt")).unwrap(),
            b"deep"
        );
        assert!(!destination.join("Music/Other Playlist").exists());
    }

    #[test]
    fn extracts_multiple_selected_folders() {
        let dir = TestDir::new("multiple-folders");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &["Folder A/", "Folder B/", "Folder C/"],
            &[
                ("Folder A/a.txt", b"a"),
                ("Folder B/b.txt", b"b"),
                ("Folder C/c.txt", b"c"),
            ],
        );

        let destination = dir.path.join("out");
        let selection = ExtractionSelection::Selected(HashSet::from([
            "Folder A/".to_owned(),
            "Folder B/".to_owned(),
        ]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(fs::read(destination.join("Folder A/a.txt")).unwrap(), b"a");
        assert_eq!(fs::read(destination.join("Folder B/b.txt")).unwrap(), b"b");
        assert!(!destination.join("Folder C").exists());
    }

    #[test]
    fn extracts_selected_folder_and_individual_file() {
        let dir = TestDir::new("folder-and-file");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &["Folder/"],
            &[
                ("Folder/nested.txt", b"nested"),
                ("single.txt", b"single"),
                ("other.txt", b"other"),
            ],
        );

        let destination = dir.path.join("out");
        let selection = ExtractionSelection::Selected(HashSet::from([
            "Folder/".to_owned(),
            "single.txt".to_owned(),
        ]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(
            fs::read(destination.join("Folder/nested.txt")).unwrap(),
            b"nested"
        );
        assert_eq!(fs::read(destination.join("single.txt")).unwrap(), b"single");
        assert!(!destination.join("other.txt").exists());
    }

    #[test]
    fn extracts_selected_empty_folder() {
        let dir = TestDir::new("empty-folder");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(&archive, &["Music/Empty/"], &[("Music/song.mp3", b"root")]);

        let destination = dir.path.join("out");
        let selection = ExtractionSelection::Selected(HashSet::from(["Music/Empty/".to_owned()]));
        let (result, events) = run_extract_with_events(&archive, &destination, selection);
        let summary = result.unwrap();

        assert_eq!(summary.files_extracted, 0);
        assert!(summary.directories_created >= 1);
        assert!(destination.join("Music/Empty").is_dir());
        assert!(!destination.join("Music/song.mp3").exists());

        let started = events.iter().find_map(|event| match event {
            ExtractionEvent::Started { total_files, .. } => Some(*total_files),
            _ => None,
        });
        assert_eq!(started, Some(0));
    }

    #[test]
    fn does_not_extract_sibling_directories() {
        let dir = TestDir::new("sibling-folders");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &[
                "Music/Climber Playlist/",
                "Music/Climber Playlist Backup/",
                "Music/Other Playlist/",
            ],
            &[
                ("Music/Climber Playlist/song.mp3", b"selected"),
                ("Music/Climber Playlist Backup/song.mp3", b"backup"),
                ("Music/Other Playlist/song.mp3", b"other"),
            ],
        );

        let destination = dir.path.join("out");
        let selection =
            ExtractionSelection::Selected(HashSet::from(["Music/Climber Playlist/".to_owned()]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 1);
        assert_eq!(
            fs::read(destination.join("Music/Climber Playlist/song.mp3")).unwrap(),
            b"selected"
        );
        assert!(!destination.join("Music/Climber Playlist Backup").exists());
        assert!(!destination.join("Music/Other Playlist").exists());
    }

    #[test]
    fn traversal_inside_selected_folder_is_rejected() {
        let dir = TestDir::new("selected-traversal");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &["Music/Climber Playlist/"],
            &[("Music/Climber Playlist/../../escape.txt", b"bad")],
        );

        let destination = dir.path.join("out");
        let selection =
            ExtractionSelection::Selected(HashSet::from(["Music/Climber Playlist/".to_owned()]));
        let result = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        );

        assert!(matches!(result, Err(ExtractionError::UnsafePath(_))));
        assert!(!dir.path.join("escape.txt").exists());
        assert!(!destination.join("Music/Climber Playlist").exists());
    }

    #[test]
    fn cancellation_during_recursive_extraction_stops_remaining_files() {
        let dir = TestDir::new("recursive-cancel");
        let archive = dir.path.join("archive.zip");
        write_zip_tree(
            &archive,
            &["Folder/"],
            &[
                ("Folder/first.txt", b"first"),
                ("Folder/second.txt", b"second"),
                ("Folder/third.txt", b"third"),
            ],
        );

        let destination = dir.path.join("out");
        let selection = ExtractionSelection::Selected(HashSet::from(["Folder/".to_owned()]));
        let cancel = AtomicBool::new(false);
        let summary = extract_archive(
            &archive,
            &destination,
            &selection,
            &ExtractionLimits::default(),
            &cancel,
            &mut |event| {
                if let ExtractionEvent::Progress(progress) = &event
                    && progress.extracted_files == 1
                {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.files_extracted, 1);
        assert!(destination.join("Folder/first.txt").exists());
        assert!(!destination.join("Folder/second.txt").exists());
        assert!(!destination.join("Folder/third.txt").exists());
        assert!(
            fs::read_dir(destination.join("Folder"))
                .unwrap()
                .all(|entry| !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".craftpack-part-"))
        );
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        assert!(safe_relative_path("../escape.txt").is_err());
        assert!(safe_relative_path("foo/../../escape.txt").is_err());
        assert!(safe_relative_path("..\\escape.txt").is_err());
        assert!(safe_relative_path("/etc/passwd").is_err());
        assert!(safe_relative_path("C:\\Windows\\evil.txt").is_err());
        assert!(safe_relative_path("").is_err());
        assert!(safe_relative_path(".").is_err());

        assert_eq!(
            safe_relative_path("folder/file.txt").unwrap(),
            PathBuf::from("folder/file.txt")
        );
        assert_eq!(
            safe_relative_path("folder\\file.txt").unwrap(),
            PathBuf::from("folder/file.txt")
        );
    }

    #[test]
    fn traversal_aborts_before_writing_anything() {
        let dir = TestDir::new("traversal");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[("../escaped.txt", b"bad"), ("safe.txt", b"good")],
        );

        let destination = dir.path.join("out");
        let result = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        );

        assert!(matches!(result, Err(ExtractionError::UnsafePath(_))));
        assert!(!dir.path.join("escaped.txt").exists());
        assert!(!destination.join("safe.txt").exists());
    }

    #[test]
    fn duplicate_entries_do_not_overwrite_the_first_copy() {
        let dir = TestDir::new("duplicate");
        let archive = dir.path.join("archive.zip");
        write_raw_zip(
            &archive,
            &[
                ("duplicate.txt", b"first", 0o100644 << 16),
                ("./duplicate.txt", b"second", 0o100644 << 16),
            ],
        );

        let destination = dir.path.join("out");
        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 1);
        assert_eq!(summary.skipped_entries, 1);
        assert_eq!(
            fs::read(destination.join("duplicate.txt")).unwrap(),
            b"first"
        );
        assert!(
            summary
                .warnings
                .iter()
                .any(|warning| warning.contains("duplicate"))
        );
    }

    #[test]
    fn existing_files_are_not_overwritten() {
        let dir = TestDir::new("no-overwrite");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[("hello.txt", b"new")]);

        let destination = dir.path.join("out");
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("hello.txt"), b"old").unwrap();

        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 0);
        assert_eq!(summary.skipped_entries, 1);
        assert_eq!(fs::read(destination.join("hello.txt")).unwrap(), b"old");
    }

    #[test]
    fn symbolic_links_are_skipped() {
        let dir = TestDir::new("symlink");
        let archive = dir.path.join("archive.zip");
        write_raw_zip(&archive, &[("link", b"../outside", 0o120777 << 16)]);

        let destination = dir.path.join("out");
        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 0);
        assert_eq!(summary.skipped_entries, 1);
        assert!(!destination.join("link").exists());
        assert!(
            summary
                .warnings
                .iter()
                .any(|warning| warning.contains("symbolic link"))
        );
    }

    #[test]
    fn extraction_limits_are_enforced() {
        let dir = TestDir::new("limits");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[("large.bin", b"12345")]);

        let limits = ExtractionLimits {
            max_entries: 100,
            max_file_bytes: 4,
            max_total_bytes: 100,
            ..ExtractionLimits::default()
        };
        let result = run_extract(
            &archive,
            &dir.path.join("out"),
            ExtractionSelection::All,
            limits,
        );

        assert!(matches!(result, Err(ExtractionError::LimitExceeded(_))));
    }

    #[test]
    fn cancellation_before_extraction_writes_nothing() {
        let dir = TestDir::new("cancel-start");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[("hello.txt", b"hello")]);

        let destination = dir.path.join("out");
        let cancel = AtomicBool::new(true);
        let mut events = Vec::new();
        let summary = extract_archive(
            &archive,
            &destination,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |event| events.push(event),
        )
        .unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.files_extracted, 0);
        assert!(!destination.join("hello.txt").exists());
    }

    #[test]
    fn copy_stops_when_cancelled_during_streaming() {
        struct CancelAfterFirstChunk<'a> {
            data: &'a [u8],
            offset: usize,
            cancel: &'a AtomicBool,
        }

        impl Read for CancelAfterFirstChunk<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                if self.offset >= self.data.len() {
                    return Ok(0);
                }
                let end = (self.offset + buffer.len()).min(self.data.len());
                let count = end - self.offset;
                buffer[..count].copy_from_slice(&self.data[self.offset..end]);
                self.offset = end;
                self.cancel.store(true, Ordering::Relaxed);
                Ok(count)
            }
        }

        let cancel = AtomicBool::new(false);
        let data = vec![7_u8; COPY_BUFFER_SIZE * 2];
        let mut reader = CancelAfterFirstChunk {
            data: &data,
            offset: 0,
            cancel: &cancel,
        };
        let mut output = Vec::new();
        let result = copy_limited(
            &mut reader,
            &mut output,
            u64::MAX,
            &cancel,
            Path::new("archive.zip"),
            Path::new("output.bin"),
            |_| {},
        );

        assert!(matches!(result, Err(ExtractionError::Cancelled)));
        assert_eq!(output.len(), COPY_BUFFER_SIZE);
    }

    #[test]
    fn cancellation_after_first_file_stops_before_second() {
        let dir = TestDir::new("cancel-mid");
        let archive = dir.path.join("archive.zip");
        write_zip(
            &archive,
            &[("first.txt", b"first"), ("second.txt", b"second")],
        );

        let destination = dir.path.join("out");
        let cancel = AtomicBool::new(false);
        let summary = extract_archive(
            &archive,
            &destination,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |event| {
                if let ExtractionEvent::Progress(progress) = &event
                    && progress.extracted_files == 1
                {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap();

        assert!(summary.cancelled);
        assert_eq!(summary.files_extracted, 1);
        assert!(destination.join("first.txt").exists());
        assert!(!destination.join("second.txt").exists());
        assert!(fs::read_dir(&destination).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".craftpack-part-")
        }));
    }

    #[test]
    fn temp_file_guard_removes_incomplete_files() {
        let dir = TestDir::new("temp-guard");
        let path = dir.path.join(".craftpack-part-test");
        fs::write(&path, b"partial").unwrap();

        {
            let _guard = TempFileGuard::new(path.clone());
        }

        assert!(!path.exists());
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
    fn extracts_all_files_from_tar_gz() {
        let dir = TestDir::new("tar-gz");
        let archive = dir.path.join("archive.tar.gz");
        write_tar_archive(
            &archive,
            ArchiveFormat::TarGz,
            &[("hello.txt", b"hello"), ("folder/nested.txt", b"nested")],
        );

        let destination = dir.path.join("out");
        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert_eq!(fs::read(destination.join("hello.txt")).unwrap(), b"hello");
        assert_eq!(
            fs::read(destination.join("folder/nested.txt")).unwrap(),
            b"nested"
        );
    }

    #[test]
    fn extracts_selected_files_from_tar_bz2_and_zst() {
        for format in [
            ArchiveFormat::TarBz2,
            ArchiveFormat::TarXz,
            ArchiveFormat::TarZst,
        ] {
            let dir = TestDir::new("tar-selected");
            let archive = dir.path.join(format!("archive.{}", format.extension()));
            write_tar_archive(
                &archive,
                format,
                &[
                    ("one.txt", b"one"),
                    ("two.txt", b"two"),
                    ("three.txt", b"three"),
                ],
            );

            let destination = dir.path.join("out");
            let selection = ExtractionSelection::Selected(HashSet::from([
                "one.txt".to_owned(),
                "three.txt".to_owned(),
            ]));
            let summary = run_extract(
                &archive,
                &destination,
                selection,
                ExtractionLimits::default(),
            )
            .unwrap();

            assert_eq!(summary.files_extracted, 2, "{format:?}");
            assert_eq!(fs::read(destination.join("one.txt")).unwrap(), b"one");
            assert_eq!(fs::read(destination.join("three.txt")).unwrap(), b"three");
            assert!(!destination.join("two.txt").exists());
        }
    }

    #[test]
    fn tar_selected_folder_extracts_recursively() {
        let dir = TestDir::new("tar-folder");
        let archive = dir.path.join("archive.tar.zst");
        write_tar_archive(
            &archive,
            ArchiveFormat::TarZst,
            &[
                ("Music/Climber Playlist/song1.mp3", b"one"),
                ("Music/Climber Playlist/Albums/album.mp3", b"album"),
                ("Music/Other/song.mp3", b"other"),
            ],
        );

        let destination = dir.path.join("out");
        let selection =
            ExtractionSelection::Selected(HashSet::from(["Music/Climber Playlist/".to_owned()]));
        let summary = run_extract(
            &archive,
            &destination,
            selection,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 2);
        assert!(
            destination
                .join("Music/Climber Playlist/song1.mp3")
                .exists()
        );
        assert!(
            destination
                .join("Music/Climber Playlist/Albums/album.mp3")
                .exists()
        );
        assert!(!destination.join("Music/Other").exists());
    }

    fn write_raw_tar_entries(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut builder = tar::Builder::new(file);

        for (name, data) in entries {
            let mut header = tar::Header::new_old();
            let name_bytes = name.as_bytes();
            header.as_old_mut().name[..name_bytes.len()].copy_from_slice(name_bytes);
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_cksum();
            builder.append(&header, *data).unwrap();
        }

        builder.into_inner().unwrap();
    }

    #[test]
    fn tar_traversal_is_rejected_before_writing() {
        let dir = TestDir::new("tar-traversal");
        let archive = dir.path.join("archive.tar");
        write_raw_tar_entries(
            &archive,
            &[("../escaped.txt", b"bad"), ("safe.txt", b"good")],
        );

        let destination = dir.path.join("out");
        let result = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        );

        assert!(matches!(result, Err(ExtractionError::UnsafePath(_))));
        assert!(!dir.path.join("escaped.txt").exists());
        assert!(!destination.join("safe.txt").exists());
    }

    #[test]
    fn tar_extraction_does_not_overwrite_existing_files() {
        let dir = TestDir::new("tar-no-overwrite");
        let archive = dir.path.join("archive.tar.gz");
        write_tar_archive(&archive, ArchiveFormat::TarGz, &[("hello.txt", b"new")]);

        let destination = dir.path.join("out");
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("hello.txt"), b"old").unwrap();

        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 0);
        assert_eq!(summary.skipped_entries, 1);
        assert_eq!(fs::read(destination.join("hello.txt")).unwrap(), b"old");
    }

    fn crc32_test(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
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

    fn write_encrypted_zip_for_test(path: &Path, name: &str, data: &[u8], password: &[u8]) {
        let crc = crc32_test(data);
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
        let mut payload = Vec::with_capacity(12 + data.len());
        let mut header = [0x5a_u8; 12];
        header[11] = (crc >> 24) as u8;
        for byte in header.into_iter().chain(data.iter().copied()) {
            let key = stream_byte(&keys);
            update(&mut keys, byte);
            payload.push(byte ^ key);
        }

        let name_bytes = name.as_bytes();
        let size = payload.len() as u32;
        let uncomp_size = data.len() as u32;
        let mut out = Vec::new();
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        let cd_offset = out.len() as u32;
        out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(name_bytes);

        let cd_size = (out.len() as u32) - cd_offset;
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());

        fs::write(path, out).unwrap();
    }

    #[test]
    fn decrypts_zip_entry_with_correct_password() {
        let dir = TestDir::new("zip-decrypt-ok");
        let archive = dir.path.join("secret.zip");
        let payload = b"decrypted contents";
        write_encrypted_zip_for_test(&archive, "secret.txt", payload, b"hunter2");

        let listed = crate::archive::list_entries(&archive).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].encrypted);

        let destination = dir.path.join("out");
        let cancel = AtomicBool::new(false);
        let summary = extract_with_password(
            &archive,
            "hunter2",
            &destination,
            &ExtractionSelection::Selected(["secret.txt".to_owned()].into_iter().collect()),
            &ExtractionLimits::default(),
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 1);
        assert_eq!(summary.skipped_entries, 0);
        assert_eq!(fs::read(destination.join("secret.txt")).unwrap(), payload);
    }

    #[test]
    fn skips_encrypted_zip_entry_without_password() {
        let dir = TestDir::new("zip-decrypt-skip");
        let archive = dir.path.join("secret.zip");
        write_encrypted_zip_for_test(&archive, "secret.txt", b"secret", b"hunter2");

        let destination = dir.path.join("out");
        let summary = run_extract(
            &archive,
            &destination,
            ExtractionSelection::All,
            ExtractionLimits::default(),
        )
        .unwrap();

        assert_eq!(summary.files_extracted, 0);
        assert_eq!(summary.skipped_entries, 1);
        assert!(!destination.join("secret.txt").exists());
    }

    #[test]
    fn wrong_password_fails_without_writing_output() {
        let dir = TestDir::new("zip-decrypt-fail");
        let archive = dir.path.join("secret.zip");
        write_encrypted_zip_for_test(&archive, "secret.txt", b"secret", b"hunter2");

        let destination = dir.path.join("out");
        let cancel = AtomicBool::new(false);
        let result = extract_with_password(
            &archive,
            "wrong",
            &destination,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |_| {},
        );

        assert!(result.is_err());
        assert!(!destination.join("secret.txt").exists());
    }

    #[test]
    fn zip_overwrite_replaces_regular_files_only() {
        let dir = TestDir::new("zip-overwrite");
        let archive = dir.path.join("archive.zip");
        write_zip(&archive, &[("hello.txt", b"new"), ("folder", b"skip")]);
        let destination = dir.path.join("out");
        fs::create_dir_all(destination.join("folder")).unwrap();
        fs::write(destination.join("hello.txt"), b"old").unwrap();
        let limits = ExtractionLimits {
            overwrite_existing: true,
            ..ExtractionLimits::default()
        };
        let summary =
            run_extract(&archive, &destination, ExtractionSelection::All, limits).unwrap();
        assert_eq!(summary.files_extracted, 1);
        assert!(destination.join("folder").is_dir());
        assert_eq!(fs::read(destination.join("hello.txt")).unwrap(), b"new");
    }

    #[test]
    fn overwrites_existing_files_when_enabled() {
        let dir = TestDir::new("overwrite-existing");
        let archive = dir.path.join("archive.tar");
        write_tar_archive(
            &archive,
            ArchiveFormat::Tar,
            &[("hello.txt", b"new contents")],
        );

        let destination = dir.path.join("out");
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("hello.txt"), b"old contents").unwrap();

        let limits = ExtractionLimits {
            overwrite_existing: true,
            ..ExtractionLimits::default()
        };
        let summary =
            run_extract(&archive, &destination, ExtractionSelection::All, limits).unwrap();

        assert_eq!(summary.files_extracted, 1);
        assert_eq!(summary.skipped_entries, 0);
        assert_eq!(
            fs::read(destination.join("hello.txt")).unwrap(),
            b"new contents"
        );
    }
}
