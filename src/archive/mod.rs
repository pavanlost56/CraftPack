pub mod rar;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use zeroize::Zeroizing;

pub type ArchivePassword = Arc<Zeroizing<String>>;
pub const PASSWORD_REQUIRED: &str = "Enter the archive password.";

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub compressed_size: u64,
    pub is_dir: bool,
    pub encrypted: bool,
}

/// Archive containers CraftPack can open, browse, extract and test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
}

impl ArchiveFormat {
    /// Extensions accepted by the open dialog. `rfd` matches suffixes, so
    /// compound extensions such as `tar.gz` are represented by their final
    /// component (`gz`).
    pub const OPEN_EXTENSIONS: &'static [&'static str] = &[
        "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "tbz", "xz", "txz", "zst", "tzst",
    ];

    /// Best-effort detection from the file name alone.
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())?;

        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") || name.ends_with(".tbz") {
            Some(Self::TarBz2)
        } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
            Some(Self::TarXz)
        } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
            Some(Self::TarZst)
        } else if name.ends_with(".tar") {
            Some(Self::Tar)
        } else if name.ends_with(".rar") {
            Some(Self::Rar)
        } else if name.ends_with(".7z") {
            Some(Self::SevenZ)
        } else if name.ends_with(".zip") {
            Some(Self::Zip)
        } else {
            None
        }
    }

    fn from_magic(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"Rar!\x1a\x07\x00") || bytes.starts_with(b"Rar!\x1a\x07\x01\x00") {
            return Some(Self::Rar);
        }
        if bytes.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
            return Some(Self::SevenZ);
        }
        if bytes.starts_with(b"PK\x03\x04")
            || bytes.starts_with(b"PK\x05\x06")
            || bytes.starts_with(b"PK\x07\x08")
        {
            return Some(Self::Zip);
        }
        if bytes.starts_with(&[0x1f, 0x8b]) {
            return Some(Self::TarGz);
        }
        if bytes.starts_with(b"BZh") {
            return Some(Self::TarBz2);
        }
        if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
            return Some(Self::TarXz);
        }
        if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
            return Some(Self::TarZst);
        }
        if bytes.len() >= 262 && &bytes[257..262] == b"ustar" {
            return Some(Self::Tar);
        }
        None
    }

    /// Detects the format using magic bytes first, then the file extension.
    pub fn detect(path: &Path) -> Result<Self> {
        let mut file =
            File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
        let mut magic = [0_u8; 512];
        let read = file
            .read(&mut magic)
            .with_context(|| format!("Could not read {}", path.display()))?;

        if let Some(format) = Self::from_magic(&magic[..read]) {
            return Ok(format);
        }
        if let Some(format) = Self::from_path(path) {
            return Ok(format);
        }

        bail!(
            "Unsupported archive format for {} (supported: ZIP, 7Z, RAR, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST)",
            path.display()
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z",
            Self::Rar => "RAR",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarXz => "TAR.XZ",
            Self::TarZst => "TAR.ZST",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Rar => "rar",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarBz2 => "tar.bz2",
            Self::TarXz => "tar.xz",
            Self::TarZst => "tar.zst",
        }
    }
}

/// Reads archive metadata for every supported container. Does not extract
/// file contents.
#[cfg(test)]
pub fn list_entries(path: &Path) -> Result<Vec<ArchiveEntry>> {
    list_with_password(path, "", &std::sync::atomic::AtomicBool::new(false))
}
pub fn list_with_password(
    path: &Path,
    password: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<ArchiveEntry>> {
    match ArchiveFormat::detect(path)? {
        ArchiveFormat::Rar => {
            rar::with_cancel(
                cancel,
                |token| Ok(rar::open(path, password, token)?.entries),
            )
        }
        ArchiveFormat::SevenZ => list_7z_entries(path, password),
        ArchiveFormat::Zip => list_zip_entries(path),
        format => list_tar_entries(path, format),
    }
}

/// Reads 7z archive metadata. Does not extract file contents.
pub fn list_7z_entries(path: &Path, password: &str) -> Result<Vec<ArchiveEntry>> {
    let pass = if password.is_empty() {
        sevenz_rust2::Password::empty()
    } else {
        sevenz_rust2::Password::new(password)
    };
    let reader = match sevenz_rust2::ArchiveReader::open(path, pass) {
        Ok(reader) => reader,
        Err(sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)) => {
            bail!(PASSWORD_REQUIRED);
        }
        Err(err) => {
            return Err(anyhow::Error::msg(err.to_string()))
                .with_context(|| format!("Could not open 7z archive {}", path.display()));
        }
    };

    let archive = reader.archive();
    let encrypted_header = !password.is_empty();
    let mut entries = Vec::with_capacity(archive.files.len());
    for file in &archive.files {
        let mut name = file.name().replace('\\', "/");
        if name.is_empty() {
            continue;
        }
        if file.is_directory() && !name.ends_with('/') {
            name.push('/');
        }
        let encrypted = encrypted_header
            || archive.blocks.iter().any(|block| {
                block.coders.iter().any(|coder| {
                    coder.encoder_method_id() == sevenz_rust2::EncoderMethod::ID_AES256_SHA256
                })
            });
        entries.push(ArchiveEntry {
            name,
            size: file.size(),
            compressed_size: file.compressed_size,
            is_dir: file.is_directory(),
            encrypted,
        });
    }
    Ok(entries)
}

/// Reads ZIP central-directory metadata. Does not extract file contents.
pub fn list_zip_entries(path: &Path) -> Result<Vec<ArchiveEntry>> {
    let file = File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).context("This file is not a valid ZIP archive")?;

    let mut entries = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let entry = zip
            .by_index_raw(index)
            .with_context(|| format!("Could not read ZIP entry {index}"))?;
        entries.push(ArchiveEntry {
            name: entry.name().to_owned(),
            size: entry.size(),
            compressed_size: entry.compressed_size(),
            is_dir: entry.is_dir(),
            encrypted: entry.encrypted(),
        });
    }
    Ok(entries)
}

/// Opens a TAR stream through the decompressor implied by `format`.
pub(crate) fn open_tar_reader(path: &Path, format: ArchiveFormat) -> Result<Box<dyn Read>> {
    let file = File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
    let reader: Box<dyn Read> = match format {
        ArchiveFormat::Rar => bail!("RAR archives are not TAR streams"),
        ArchiveFormat::SevenZ => bail!("7z archives are not TAR streams"),
        ArchiveFormat::Zip => bail!("ZIP archives are not TAR streams"),
        ArchiveFormat::Tar => Box::new(BufReader::new(file)),
        ArchiveFormat::TarGz => Box::new(flate2::read::GzDecoder::new(BufReader::new(file))),
        ArchiveFormat::TarBz2 => Box::new(bzip2::read::BzDecoder::new(BufReader::new(file))),
        ArchiveFormat::TarXz => Box::new(lzma_rust2::XzReader::new(BufReader::new(file), true)),
        ArchiveFormat::TarZst => Box::new(
            zstd::stream::read::Decoder::new(BufReader::new(file))
                .context("Could not start Zstandard decoder")?,
        ),
    };
    Ok(reader)
}

/// Reads every entry header in a TAR stream. TAR stores no per-entry
/// compressed size, so `compressed_size` mirrors the uncompressed size.
pub fn list_tar_entries(path: &Path, format: ArchiveFormat) -> Result<Vec<ArchiveEntry>> {
    let reader = open_tar_reader(path, format)?;
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();

    for entry in archive
        .entries()
        .with_context(|| format!("Could not read {} archive", format.label()))?
    {
        let entry = entry.with_context(|| format!("Could not read {} entry", format.label()))?;
        let is_dir = entry.header().entry_type().is_dir();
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
        let size = entry.header().size().unwrap_or(0);
        entries.push(ArchiveEntry {
            name,
            size,
            compressed_size: size,
            is_dir,
            encrypted: false,
        });
    }

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    fn temp_path(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "craftpack-format-test-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn write_tar(path: &Path, format: ArchiveFormat, files: &[(&str, &[u8])]) {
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
    fn detects_formats_from_extensions() {
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.zip")),
            Some(ArchiveFormat::Zip)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.tar")),
            Some(ArchiveFormat::Tar)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.tar.gz")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.tgz")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.TAR.BZ2")),
            Some(ArchiveFormat::TarBz2)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.tar.zst")),
            Some(ArchiveFormat::TarZst)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.tar.xz")),
            Some(ArchiveFormat::TarXz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.txz")),
            Some(ArchiveFormat::TarXz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("a.7z")),
            Some(ArchiveFormat::SevenZ)
        );
    }

    #[test]
    fn detects_formats_from_magic_bytes() {
        let dir = temp_path("magic");
        let zip_path = dir.join("actually-a-zip.bin");
        std::fs::write(&zip_path, b"PK\x05\x06\0\0\0\0").unwrap();
        assert_eq!(
            ArchiveFormat::detect(&zip_path).unwrap(),
            ArchiveFormat::Zip
        );

        let sevenz_path = dir.join("actually-7z.bin");
        std::fs::write(&sevenz_path, [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c, 0x00]).unwrap();
        assert_eq!(
            ArchiveFormat::detect(&sevenz_path).unwrap(),
            ArchiveFormat::SevenZ
        );

        let gz_path = dir.join("actually-gzip.bin");
        std::fs::write(&gz_path, [0x1f, 0x8b, 0x08, 0x00]).unwrap();
        assert_eq!(
            ArchiveFormat::detect(&gz_path).unwrap(),
            ArchiveFormat::TarGz
        );

        let unknown = dir.join("notes.txt");
        std::fs::write(&unknown, b"plain text").unwrap();
        assert!(ArchiveFormat::detect(&unknown).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_entries_in_supported_tar_containers() {
        let dir = temp_path("tar-list");
        for format in [
            ArchiveFormat::Tar,
            ArchiveFormat::TarGz,
            ArchiveFormat::TarBz2,
            ArchiveFormat::TarXz,
            ArchiveFormat::TarZst,
        ] {
            let path = dir.join(format!("archive.{}", format.extension()));
            write_tar(&path, format, &[("hello.txt", b"hello"), ("dir/", b"")]);

            let entries = list_entries(&path).unwrap();
            let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
            assert!(names.contains(&"hello.txt"), "{format:?}");
            assert!(names.contains(&"dir/"), "{format:?}");
            assert!(
                entries
                    .iter()
                    .find(|entry| entry.name == "hello.txt")
                    .unwrap()
                    .size
                    == 5
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
