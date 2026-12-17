use super::{ArchiveEntry, PASSWORD_REQUIRED};
use anyhow::{Context, Result, bail, ensure};
use rars::{Archive, ArchiveReadOptions, ErrorKind, ReadCancellation};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub struct Set {
    pub volumes: Vec<Archive>,
    pub entries: Vec<ArchiveEntry>,
    pub keys: Vec<Vec<u8>>,
}

// Adapt CraftPack's cancellation flag to the decoder, including long solid streams.
pub fn with_cancel<T>(cancel: &AtomicBool, run: impl FnOnce(&ReadCancellation) -> T) -> T {
    let token = ReadCancellation::new();
    if cancel.load(Ordering::Relaxed) {
        token.cancel();
    }
    std::thread::scope(|scope| {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let signal = token.clone();
        scope.spawn(move || {
            while matches!(
                wait.recv_timeout(Duration::from_millis(50)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                if cancel.load(Ordering::Relaxed) {
                    signal.cancel();
                    break;
                }
            }
        });
        let result = run(&token);
        drop(done);
        result
    })
}

pub fn options<'a>(password: &'a str, token: &'a ReadCancellation) -> ArchiveReadOptions<'a> {
    let mut opts = ArchiveReadOptions::new()
        .with_cancellation(token)
        .with_max_header_count(100_010)
        .with_max_header_bytes(48 << 20)
        .with_max_reader_workspace_bytes(512 << 20)
        .with_max_rar50_dictionary_bytes(256 << 20)
        .with_max_member_output_bytes(4 << 30)
        .with_max_total_output_bytes(16 << 30);
    opts.strict_member_sizes = true;
    if !password.is_empty() {
        opts.password = Some(password.as_bytes());
    }
    opts
}

pub fn open(path: &Path, password: &str, token: &ReadCancellation) -> Result<Set> {
    let mut volumes: Vec<Archive> = Vec::new();
    let mut next = path.to_owned();
    let mut headers = 0;
    let mut names = 0usize;
    loop {
        ensure!(volumes.len() < 1024, "Too many RAR volumes");
        if !volumes.is_empty() {
            let metadata = next
                .symlink_metadata()
                .with_context(|| format!("Missing RAR volume {}", next.display()))?;
            ensure!(
                next.parent() == path.parent() && metadata.is_file(),
                "Invalid RAR volume"
            );
        }
        let volume =
            match rars::ArchiveReader::read_path_with_options(&next, options(password, token)) {
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::PasswordRequired | ErrorKind::BadPassword
                    ) =>
                {
                    bail!(PASSWORD_REQUIRED)
                }
                result => result?,
            };
        ensure!(
            !volumes.is_empty() || volume.is_first_volume() != Some(false),
            "Open the first RAR volume"
        );
        for member in volume.members() {
            headers += 1;
            names += member.meta.name.len();
            ensure!(
                headers <= 100_000 && names <= 48 << 20,
                "RAR directory exceeds limits"
            );
        }
        let more = volume.has_next_volume() == Some(true);
        volumes.push(volume);
        if !more {
            break;
        }
        next = volumes[0]
            .volume_path(path, volumes.len())
            .context("Cannot determine the next RAR volume")?;
    }
    let mut entries = Vec::new();
    let mut keys = Vec::new();
    let encoding = volumes[0].detect_legacy_name_encoding();
    for member in rars::volume_members(&volumes)? {
        let meta = &member.meta;
        if meta.is_redirection || rars::output_links::is_legacy_symlink_member(meta) {
            continue;
        }
        let mut name = std::str::from_utf8(&member.decoded_name(encoding)?)
            .context("Invalid RAR filename")?
            .replace('\\', "/");
        if meta.is_directory && !name.ends_with('/') {
            name.push('/');
        }
        keys.push(meta.name.clone());
        entries.push(ArchiveEntry {
            name,
            size: meta.unpacked_size,
            compressed_size: meta.packed_size,
            is_dir: meta.is_directory,
            encrypted: meta.is_encrypted,
        });
    }
    Ok(Set {
        volumes,
        entries,
        keys,
    })
}
