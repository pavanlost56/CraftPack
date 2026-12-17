<p align="center">
  <img src="assets/icon.png" alt="CraftPack logo, a zippered white parcel on a blue tile" width="128" height="128">
</p>

# CraftPack

CraftPack is an open-source desktop archive manager built with Rust and `egui`. Browse, test and extract RAR, ZIP, 7Z and TAR archives. Create ZIP, 7Z and TAR archives.

[Compression settings](docs/compression.md) · [Build and test](#build-and-test) · [Website](https://craftpack.pages.dev/) · [Documentation](https://craftpack.pages.dev/#docs/getting-started) · [Website source](website/README.md) · [Logo assets](assets/README.md) · [License](LICENSE)

## Install on macOS

[Download the published Mac build (0.1.0, without RAR)](https://github.com/pavanlost56/CraftPack/releases/download/v0.1.0/CraftPack-v0.1.0-arm64.dmg) · [SHA256SUMS.txt](https://github.com/pavanlost56/CraftPack/releases/download/v0.1.0/SHA256SUMS.txt) · [All releases](https://github.com/pavanlost56/CraftPack/releases)

This preview requires an **Apple Silicon Mac (M-series)** and targets macOS 12 Monterey or later. Intel Macs are unsupported. The deployment target is 12.0. Testing was performed on macOS 27.3.

1. Download the DMG and checksum file into the same folder. In Terminal, run `shasum -a 256 -c SHA256SUMS.txt` there. Stop if verification fails.
2. Open the disk image, drag **CraftPack** to **Applications**, then eject the volume.
3. Launch CraftPack from Applications.

**Signing** — This preview uses an ad hoc signature. It has no Developer ID signature or Apple notarization. Gatekeeper may block downloaded copies. Only open a build you trust. Leave system security protections enabled.

## Mac toolbar and settings

In the local 0.1.1 build, choose **Settings** in the toolbar or press **⌘,**. Preferences save automatically on this Mac. **Compression** sets the format, method and level for new archives. **Extraction** sets the destination and folder behavior. Choose a custom folder under **File Access** first. **Performance** adjusts extraction limits. **Passwords** can require a password for new 7Z files. Passwords stay out of saved preferences.

Open a single archive in Finder using **Open With → CraftPack**. With automatic drag and drop, dropping a single archive opens it. Dropping a folder, an ordinary file or multiple items starts compression.

| Shortcut | Action |
| --- | --- |
| ⌘O | Open archive |
| ⌘N | New archive |
| ⌘E | Extract |
| ⌘T | Test archive |
| ⌘I | Archive information |
| ⌘R | Refresh listing |
| ⌘W | Close window |

## Get started

### Extract a RAR archive

Starting with 0.1.1, choose **Open Archive** and select a `.rar` file, or drop it onto CraftPack. For split archives, keep the parts together and open the first volume, such as `photos.part1.rar`. Select **Extract**, choose a destination and extract everything or just the selected entries. Enter the password when prompted or in the Extract dialog.

CraftPack reads RAR files locally using the Rust `rars` library. No external helper is required. The decoder skips links and checks file integrity before publishing extracted files. Split sets may require decoding unselected files too.

### Create an archive

1. Choose **New Archive** or **Compress**. Use **Add Files…**, **Add Folder…**, or drag and drop files into the dialog to select the contents.
2. Choose the format and compression settings. For sharing, ZIP with **Deflate** at **Normal** is a good default. Use **7Z** for LZMA2 compression and optional AES-256 password encryption.
3. Check **Save as**. The extension must match the format. Choose a new filename if the destination exists.
4. Click **Compress**. CraftPack opens the finished archive and shows its size alongside the original size.

### Browse, test, decrypt, and extract

- Choose **Open Archive** (or drop an archive onto the window) and double-click a folder to enter it. Search covers the entire archive. Double-click a matching file to reveal its folder.
- Choose **Test → Start** to check integrity without extracting files. ZIP checks include CRC32 validation.
- Right-click any entry in a ZIP, RAR or 7Z archive and choose **Decrypt…** to decrypt and extract it with a password.
- Choose **Extract**, select a destination, and choose all entries or only your selection. By default, **Extract into folder** places extracted contents inside a subfolder named after the archive; you can also toggle **Overwrite existing files**.
- Use **Cancel** to stop a running job.

## Format guide

| Format | Open and extract | Create |
| --- | --- | --- |
| RAR | `.rar`, including solid, password-protected and multipart archives | Unsupported |
| ZIP | `.zip` with Store, Deflate, Deflate64, Bzip2, LZMA, XZ, Zstandard or PPMd (plus ZipCrypto decryption) | Store, Deflate, Bzip2 or Zstandard. ZIP64 is automatic for large entries. |
| 7Z | `.7z` (LZMA/LZMA2, Bzip2, PPMd, AES-256 encrypted archives) | `.7z` (LZMA2 with optional AES-256 password protection) |
| TAR | `.tar` | Uncompressed |
| TAR.GZ | `.tar.gz`, `.tgz` | gzip |
| TAR.BZ2 | `.tar.bz2`, `.tbz2`, `.tbz` | bzip2 |
| TAR.XZ | `.tar.xz`, `.txz` | XZ |
| TAR.ZST | `.tar.zst`, `.tzst` | Zstandard |

## Limits and troubleshooting

- **File skipped** — By default, CraftPack skips existing destination files unless **Overwrite existing files** is enabled. Symbolic links and special files are skipped during creation and extraction.
- **Extraction limit exceeded** — Defaults are 100,000 entries, 4 GiB per file and 16 GiB total. ZIP64 creation does not raise extraction limits. Unsafe paths are rejected.
- **Unexpected file type** — Standalone gzip, bzip2, XZ and Zstandard streams must contain a TAR archive. CraftPack does not support CAB, ISO, or editing archives in place.

## Build and test

Developers need a recent stable Rust toolchain supporting edition 2024. The macOS packaging script creates `target/CraftPack.app` with the application icon. This local build is not signed with a Developer ID or notarized.

```sh
cargo run --locked
scripts/package-macos.sh debug
rustup target add aarch64-apple-darwin
scripts/package-macos.sh release
```

To build the disk image on a Mac with the Xcode Command Line Tools, run the following from the repository root after installing the Apple Silicon Rust target.

```sh
/usr/bin/python3 -m venv target/dmg-env
target/dmg-env/bin/pip install dmgbuild==1.6.5 Pillow==11.3.0
PATH="$PWD/target/dmg-env/bin:$PATH" scripts/dmg.sh
```

The installer and SHA-256 manifest are written to `dist/`. The app resources include the MIT license and third-party notices.

Run the test suite and code checks with the following commands.

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
```

## Project layout

| Path | Responsibility |
| --- | --- |
| [src/main.rs](src/main.rs) | Desktop UI, navigation, selection, drag-and-drop and operation state |
| [src/archive](src/archive/) | Format detection, listing, RAR, 7Z and TAR/ZIP readers |
| [src/create.rs](src/create.rs), [src/extract.rs](src/extract.rs), [src/test_archive.rs](src/test_archive.rs) | Creation, extraction, decryption and integrity workers |
| [assets](assets/) | Logo, desktop icon, macOS icon set and favicon |
| [scripts](scripts/) | Icon generation and macOS packaging |
