use super::*;
use crate::archive::{list_entries, list_with_password};
use crate::test_archive::test_with_password;

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/rar")
        .join(name)
}

fn unpack(
    path: &Path,
    password: &str,
    out: &Path,
    selection: ExtractionSelection,
) -> Result<ExtractionSummary, ExtractionError> {
    extract_with_password(
        path,
        password,
        out,
        &selection,
        &ExtractionLimits::default(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

#[test]
fn rar_legacy_and_split() {
    for (name, file, data) in [
        ("legacy.rar", "hello.txt", "CraftPack legacy".to_owned()),
        ("split.part1.rar", "big.txt", "CraftPack!".repeat(2000)),
    ] {
        let dir = TestDir::new("rar");
        let path = sample(name);
        assert_eq!(list_entries(&path).unwrap()[0].name, file);
        let result = unpack(&path, "", &dir.path, ExtractionSelection::All).unwrap();
        assert_eq!(result.files_extracted, 1);
        assert_eq!(fs::read_to_string(dir.path.join(file)).unwrap(), data);
        assert_eq!(
            test_with_password(&path, "", &AtomicBool::new(false), &mut |_| {})
                .unwrap()
                .files_checked,
            1
        );
    }
}

#[test]
fn rar_selection_and_no_overwrite() {
    for name in ["solid.rar", "sample.rar"] {
        let dir = TestDir::new("rar-select");
        let path = sample(name);
        let result = unpack(
            &path,
            "",
            &dir.path,
            ExtractionSelection::Selected(HashSet::from(["folder/".to_owned()])),
        )
        .unwrap();
        assert_eq!(result.files_extracted, 1);
        let file = dir.path.join("folder/message.txt");
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello CraftPack\n");
        assert!(!dir.path.join("second.txt").exists());
        fs::write(&file, b"old").unwrap();
        let result = unpack(&path, "", &dir.path, ExtractionSelection::All).unwrap();
        assert_eq!(result.skipped_entries, 1);
        assert_eq!(fs::read(file).unwrap(), b"old");
    }
}

#[test]
fn rar_password_retry() {
    let dir = TestDir::new("rar-key");
    let path = sample("encrypted.rar");
    for password in ["", "wrong"] {
        assert_eq!(
            list_with_password(&path, password, &AtomicBool::new(false))
                .unwrap_err()
                .to_string(),
            crate::archive::PASSWORD_REQUIRED
        );
    }
    assert!(unpack(&path, "wrong", &dir.path, ExtractionSelection::All).is_err());
    assert!(!dir.path.join("folder/message.txt").exists());
    unpack(&path, "fixture", &dir.path, ExtractionSelection::All).unwrap();
    assert_eq!(
        fs::read(dir.path.join("folder/message.txt")).unwrap(),
        b"hello CraftPack\n"
    );
}

#[test]
fn rar_rejects_traversal_corruption_and_missing_parts() {
    let dir = TestDir::new("rar-reject");
    let out = dir.path.join("out");
    assert!(matches!(
        unpack(&sample("unsafe.rar"), "", &out, ExtractionSelection::All),
        Err(ExtractionError::UnsafePath(_))
    ));
    assert!(!dir.path.join("escape.txt").exists());
    let path = dir.path.join("bad.bin");
    let mut bytes = fs::read(sample("sample.rar")).unwrap();
    let i = bytes.windows(6).position(|s| s == b"second").unwrap();
    let i = bytes[i + 6..]
        .windows(6)
        .position(|s| s == b"second")
        .unwrap()
        + i
        + 6;
    bytes[i] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert_eq!(ArchiveFormat::detect(&path).unwrap(), ArchiveFormat::Rar);
    assert!(unpack(&path, "", &out, ExtractionSelection::All).is_err());
    assert!(!out.join("folder/message.txt").exists());
    assert!(test_with_password(&path, "", &AtomicBool::new(false), &mut |_| {}).is_err());
    let part = dir.path.join("split.part1.rar");
    fs::copy(sample("split.part1.rar"), &part).unwrap();
    assert!(list_entries(&part).is_err());
    assert!(list_entries(&sample("split.part2.rar")).is_err());
}

#[test]
fn rar_limits_and_cancellation() {
    let dir = TestDir::new("rar-limits");
    let path = sample("solid.rar");
    let cancel = AtomicBool::new(false);
    let limited = ExtractionLimits {
        max_file_bytes: 128,
        ..Default::default()
    };
    assert!(matches!(
        extract_with_password(
            &path,
            "",
            &dir.path,
            &ExtractionSelection::All,
            &limited,
            &cancel,
            &mut |_| {}
        ),
        Err(ExtractionError::LimitExceeded(_))
    ));
    let result = extract_with_password(
        &path,
        "",
        &dir.path,
        &ExtractionSelection::Selected(HashSet::from(["second.txt".to_string()])),
        &limited,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.files_extracted, 1);
    cancel.store(true, Ordering::Relaxed);
    assert!(
        extract_with_password(
            &path,
            "",
            &dir.path,
            &ExtractionSelection::All,
            &ExtractionLimits::default(),
            &cancel,
            &mut |_| {}
        )
        .unwrap()
        .cancelled
    );
    assert!(!dir.path.join("big.txt").exists());
}

#[test]
fn rar_encrypted_payload_and_overwrite() {
    let path = sample("payload.rar");
    let dir = TestDir::new("rar-payload");
    assert!(list_entries(&path).unwrap()[0].encrypted);
    fs::write(dir.path.join("big.txt"), "original").unwrap();
    let limits = ExtractionLimits {
        overwrite_existing: true,
        ..Default::default()
    };
    let run = |password| {
        extract_with_password(
            &path,
            password,
            &dir.path,
            &ExtractionSelection::All,
            &limits,
            &AtomicBool::new(false),
            &mut |_| {},
        )
    };
    assert!(run("bad").is_err());
    assert_eq!(fs::read(dir.path.join("big.txt")).unwrap(), b"original");
    assert_eq!(run("fixture").unwrap().files_extracted, 1);
    assert_eq!(
        fs::read_to_string(dir.path.join("big.txt")).unwrap(),
        "CraftPack!".repeat(2000)
    );
}
