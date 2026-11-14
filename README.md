# CraftPack

CraftPack is a desktop archive manager written in Rust with [egui](https://github.com/emilk/egui)/[eframe](https://github.com/emilk/eframe). It browses archive contents, extracts files and folders, verifies archive integrity, and creates new compressed archives.

## Features

- Browse archives in a hierarchical file list with folder navigation and breadcrumbs.
- Archive-wide search with full paths and result reveal.
- Multi-select with click, Shift-click range, and Select All.
- Extract everything or only the selected files/folders, preserving directory structure.
- Verify archive integrity without writing anything to disk (ZIP CRC32 validation; full decompression for TAR streams).
- Create new archives from files and folders with a chosen format and compression level.
- Cancellable, threaded operations with live progress; the UI never blocks.
- No-overwrite safety: existing files and archive outputs are never replaced.
- Path-traversal protection and per-file/total extraction limits.
- Hide or show hidden/system metadata entries (`.DS_Store`, `__MACOSX`, `Thumbs.db`, etc.).
- Format detection by magic bytes first, then by file extension.

## Supported formats

### Open, browse, extract, and test

| Format | Extensions | Notes |
| --- | --- | --- |
| ZIP | `.zip` | Via the `zip` crate; multiple compression methods (see below). |
| TAR | `.tar` | Uncompressed POSIX/GNU TAR. |
| TAR.GZ | `.tar.gz`, `.tgz` | gzip-compressed TAR. |
| TAR.BZ2 | `.tar.bz2`, `.tbz2`, `.tbz` | bzip2-compressed TAR. |
| TAR.XZ | `.tar.xz`, `.txz` | xz/LZMA2-compressed TAR. |
| TAR.ZST | `.tar.zst`, `.tzst` | Zstandard-compressed TAR. |

### ZIP compression methods readable

Because the `zip` crate is built with these features, CraftPack can read:

- Stored (no compression)
- Deflate
- Deflate64
- Bzip2
- LZMA
- XZ
- Zstandard
- PPMd

Files using other ZIP compression methods are reported as unsupported. Encrypted ZIP entries (ZipCrypto or AES) are detected and skipped during extraction / reported during testing.

### Archive creation

| Output format | Extension | Compression |
| --- | --- | --- |
| ZIP | `.zip` | Deflate |
| TAR | `.tar` | None (uncompressed) |
| TAR.GZ | `.tar.gz` | gzip |
| TAR.BZ2 | `.tar.bz2` | bzip2 |
| TAR.XZ | `.tar.xz` | xz |
| TAR.ZST | `.tar.zst` | Zstandard |

Compression level is selectable from 1 to 9. ZIP output always uses Deflate regardless of level semantics of other formats.

Creating an archive:

1. Choose **File → New Archive...** or the **⊕ Compress** toolbar button.
2. Add files and/or folders with **Add Files...** / **Add Folder...**.
3. Pick a format and compression level; adjust the output path if needed.
4. Click **Compress**. The created archive is opened automatically.

Folders are added recursively and their relative paths are preserved. Symbolic links and special files (sockets, devices, FIFOs) are skipped with a warning. Output is written with `create_new`, so an existing archive is never overwritten; a partial file is removed if creation fails or is cancelled.

## Not supported

The following are explicitly **not** supported:

- RAR (any version)
- 7z / 7-Zip
- CAB
- ISO / disk images
- Encrypted or password-protected archives (ZIP encryption, password entry)
- Exotic/legacy containers (e.g. LHA/LZH, ARJ, ACE, ZOO, CPIO)
- Creating ZIP archives with methods other than Deflate
- Editing archives in place (add/rename/delete entries). The **Add Files...** action is a placeholder and reports that it is not implemented.

> Note: `.gz`, `.bz2`, `.xz`, and `.zst` files that are **not** TAR archives are treated as TAR streams by extension/magic and will fail to list. CraftPack handles these compressions as TAR containers, not as standalone single-file compressors.

## Safety behavior

- **Path traversal:** entries containing `..`, absolute paths, or paths escaping the destination are rejected before anything is written.
- **No overwrite:** existing destination files are skipped; existing archive outputs are refused.
- **Encrypted entries** are skipped during extraction and flagged during testing.
- **Limits:** default maximums are 100,000 entries, 4 GiB per file, and 16 GiB total extracted bytes.
- **Cancellation:** in-flight extraction, testing, and creation can be cancelled; temporary partial files are cleaned up.

## Building

Requires a recent Rust toolchain (edition 2024).

```sh
cargo build --release
cargo run --release
```

## Tests

```sh
cargo test
cargo clippy --all-targets
cargo fmt --check
```

The suite covers format detection, listing, ZIP/TAR extraction (all variants), traversal rejection, no-overwrite behavior, extraction limits, cancellation, integrity testing, and archive creation round-trips.

## Project layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | egui application, dialogs, browsing/selection state, format labels. |
| `src/archive/mod.rs` | Format enum, magic/extension detection, entry listing, TAR readers. |
| `src/extract.rs` | Multi-format extraction with selection, limits, safety, progress. |
| `src/test_archive.rs` | Integrity testing for ZIP and TAR variants. |
| `src/create.rs` | Archive creation engine for ZIP and TAR variants. |
