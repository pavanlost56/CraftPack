use super::*;
use crate::archive::rar;
use std::collections::HashMap;

pub(super) fn extract(
    path: &Path,
    password: &str,
    destination: &Path,
    selection: &ExtractionSelection,
    limits: &ExtractionLimits,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ExtractionEvent),
) -> Result<ExtractionSummary, ExtractionError> {
    let result = rar::with_cancel(cancel, |token| {
        let set = rar::open(path, password, token).map_err(archive_error)?;
        let matcher = match selection {
            ExtractionSelection::All => SelectionMatcher::All,
            ExtractionSelection::Selected(names) => SelectionMatcher::Selected {
                exact: names.clone(),
                directory_prefixes: names
                    .iter()
                    .filter(|n| n.ends_with('/'))
                    .filter_map(|n| normalized_match_name(n))
                    .collect(),
            },
        };
        let mut summary = ExtractionSummary::default();
        let mut paths = HashSet::new();
        let mut files = HashMap::new();
        let mut dirs = Vec::new();
        let mut total_bytes = 0u64;
        for (key, entry) in set.keys.iter().zip(&set.entries) {
            if !matcher.matches(&entry.name) {
                continue;
            }
            let relative = safe_relative_path(&entry.name)?;
            if !paths.insert(relative.clone()) {
                return Err(ExtractionError::Archive(format!(
                    "Ambiguous duplicate RAR path: {}",
                    entry.name
                )));
            }
            if paths.len() > limits.max_entries {
                return Err(ExtractionError::LimitExceeded(
                    "Too many RAR entries".into(),
                ));
            }
            if entry.is_dir {
                dirs.push(relative);
                continue;
            }
            if entry.size > limits.max_file_bytes
                || entry.size > limits.max_total_bytes - total_bytes
            {
                return Err(ExtractionError::LimitExceeded(entry.name.clone()));
            }
            total_bytes += entry.size;
            files.insert(key.as_slice(), (relative, entry));
        }
        if paths.is_empty() {
            return Err(ExtractionError::NoEntriesSelected);
        }
        let total_files = files.len();
        emit(ExtractionEvent::Started {
            total_files,
            total_bytes,
        });
        let root = prepare_destination(destination)?;
        let mut staged = Vec::new();
        let mut processed_files = 0;
        let mut callback_error = None;
        // Solid and split archives must be decoded in order. Discard unselected
        // payloads and keep all output temporary until checksum verification.
        let opts = rar::options(password, token)
            .with_max_member_output_bytes(limits.max_file_bytes)
            .with_max_total_output_bytes(limits.max_total_bytes);
        let mut stage = |key: &[u8]| -> rars::Result<Option<Box<dyn Write>>> {
            let Some((relative, entry)) = files.remove(key) else {
                return Ok(None);
            };

            emit(ExtractionEvent::Progress(ExtractionProgress {
                current_file: entry.name.clone(),
                processed_files,
                total_files,
                total_bytes,
                ..Default::default()
            }));
            processed_files += 1;
            let output = root.join(&relative);
            let parent = relative.parent().unwrap_or(Path::new(""));
            let prepared = ensure_directory(&root, parent).and_then(|count| {
                summary.directories_created += count;
                create_temp_file(&root.join(parent))
            });
            let (temp, file) = prepared.map_err(|error| {
                callback_error = Some(error);
                rars::Error::Cancelled
            })?;
            staged.push((TempFileGuard::new(temp), output, entry));
            Ok(Some(Box::new(file)))
        };
        let decoded = if let [volume] = set.volumes.as_slice() {
            use rars::ExtractionDecision::{Extract, Skip};
            volume
                .extract_with_control(
                    opts.with_solid_skip_budget(limits.max_total_bytes),
                    |member| {
                        if member.meta.is_directory
                            || member.meta.is_redirection
                            || rars::output_links::is_legacy_symlink_member(&member.meta)
                        {
                            return Ok(Skip);
                        }
                        Ok(stage(&member.meta.name)?.map_or(Skip, Extract))
                    },
                )
                .map(|_| ())
        } else {
            rars::extract_volumes_to_with_options(&set.volumes, opts, |meta| {
                if meta.is_directory {
                    return Ok(Box::new(io::sink()));
                }
                Ok(stage(meta.name_bytes())?.unwrap_or_else(|| Box::new(io::sink())))
            })
        };
        if let Some(error) = callback_error {
            return Err(error);
        }
        decoded.map_err(archive_error)?;
        if !files.is_empty() {
            return Err(ExtractionError::Archive("Incomplete RAR contents".into()));
        }
        for (temp, _, entry) in &staged {
            let size = fs::metadata(&temp.path)
                .map_err(|e| io_error("verify staged file", &temp.path, e))?
                .len();
            if size != entry.size {
                return Err(ExtractionError::Archive(format!(
                    "Incorrect size for {}",
                    entry.name
                )));
            }
        }
        for dir in dirs {
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                return Ok(summary);
            }
            summary.directories_created += ensure_directory(&root, &dir)?;
        }
        for (mut temp, output, entry) in staged {
            match commit_temp_file_with_policy(
                &temp.path,
                &output,
                cancel,
                limits.overwrite_existing,
            ) {
                Ok(()) => {
                    temp.disarm();
                    summary.files_extracted += 1;
                    summary.bytes_written += entry.size;
                }
                Err(ExtractionError::DestinationExists(_)) => {
                    summary.skipped_entries += 1;
                    push_warning(
                        &mut summary.warnings,
                        format!("Skipped existing path: {}", entry.name),
                    );
                }
                Err(ExtractionError::Cancelled) => {
                    summary.cancelled = true;
                    break;
                }
                Err(error) => return Err(error),
            }
            emit(ExtractionEvent::Progress(ExtractionProgress {
                current_file: entry.name.clone(),
                processed_files: total_files,
                extracted_files: summary.files_extracted,
                total_files,
                bytes_written: summary.bytes_written,
                total_bytes,
            }));
        }
        Ok(summary)
    });
    if cancel.load(Ordering::Relaxed) && result.is_err() {
        return Ok(ExtractionSummary {
            cancelled: true,
            ..Default::default()
        });
    }
    result
}
