//! The update's behaviours at its public seam: the lookup and the apply run
//! against a loopback fixture that serves `/latest`, `SHA256SUMS` and the
//! archive the way a release does, and the apply writes to a target path the
//! test names, so nothing here needs a release-stamped binary.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

use super::*;

// MARK: - The fixture release

/// One route's answer: a status, an optional `Location`, a body.
#[derive(Clone)]
struct Answer {
    status: u16,
    location: Option<String>,
    body: Vec<u8>,
}

/// A loopback HTTP server that answers each path from a fixed table, one
/// connection at a time, `Connection: close`.
struct Fixture {
    base: String,
}

impl Fixture {
    fn start(routes: impl FnOnce(&str) -> HashMap<String, Answer>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a loopback port binds");
        let port = listener.local_addr().expect("a bound address").port();
        let origin = format!("http://127.0.0.1:{port}");
        let routes = Arc::new(routes(&origin));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let routes = Arc::clone(&routes);
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().expect("a stream clones"));
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).is_err() {
                        return;
                    }
                    loop {
                        let mut header = String::new();
                        match reader.read_line(&mut header) {
                            Ok(0) | Err(_) => break,
                            Ok(_) if header == "\r\n" => break,
                            Ok(_) => {}
                        }
                    }
                    let path = request_line.split(' ').nth(1).unwrap_or("").to_string();
                    let answer = routes.get(&path).cloned().unwrap_or(Answer {
                        status: 404,
                        location: None,
                        body: b"not found".to_vec(),
                    });
                    let mut head = format!(
                        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        answer.status,
                        answer.body.len()
                    );
                    if let Some(location) = &answer.location {
                        head.push_str(&format!("Location: {location}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&answer.body);
                });
            }
        });
        Self {
            base: format!("{origin}/releases"),
        }
    }
}

fn ok(body: impl Into<Vec<u8>>) -> Answer {
    Answer {
        status: 200,
        location: None,
        body: body.into(),
    }
}

fn redirect(to: String) -> Answer {
    Answer {
        status: 302,
        location: Some(to),
        body: Vec::new(),
    }
}

/// A `.tar.gz` holding the named members, each a regular file unless its
/// content is `None`, which makes it a directory.
fn tarball(members: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, content) in members {
        let mut header = tar::Header::new_gnu();
        match content {
            Some(bytes) => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(bytes.len() as u64);
                header.set_mode(0o755);
                set_raw_path(&mut header, name);
                header.set_cksum();
                builder.append(&header, *bytes).expect("a member appends");
            }
            None => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                set_raw_path(&mut header, name);
                header.set_cksum();
                builder.append(&header, &[][..]).expect("a member appends");
            }
        }
    }
    builder
        .into_inner()
        .expect("the tar finishes")
        .finish()
        .expect("the gzip finishes")
}

/// Write the name into the header's bytes as given, so a `../` name reaches
/// the archive the way a hostile one would (the builder's own setter refuses it).
fn set_raw_path(header: &mut tar::Header, name: &str) {
    let field = &mut header.as_old_mut().name;
    field.fill(0);
    field[..name.len()].copy_from_slice(name.as_bytes());
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A shell script that answers `--version` the way a release binary does.
fn fake_binary(version: &str) -> Vec<u8> {
    format!("#!/bin/sh\necho \"tandem {version}\"\n").into_bytes()
}

const PLATFORM: &str = "darwin-arm64";
const WINDOWS: &str = "windows-x86_64";

/// A `.zip` holding the named members, each a regular file unless its content
/// is `None`, which makes it a directory. `renames` rewrite a name in the
/// finished bytes, so a name the writer would refuse (a duplicate, a `..`)
/// reaches the archive the way a hostile one would; each pair is the same length.
fn zipped(members: &[(&str, Option<&[u8]>)], renames: &[(&str, &str)]) -> Vec<u8> {
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, content) in members {
        match content {
            Some(bytes) => {
                writer.start_file(*name, options).expect("a member starts");
                writer.write_all(bytes).expect("a member writes");
            }
            None => writer
                .add_directory(*name, options)
                .expect("a directory adds"),
        }
    }
    let mut bytes = writer.finish().expect("the zip finishes").into_inner();
    for (from, to) in renames {
        assert_eq!(from.len(), to.len(), "a rename keeps the length");
        let (from, to) = (from.as_bytes(), to.as_bytes());
        let mut at = 0;
        while at + from.len() <= bytes.len() {
            if &bytes[at..at + from.len()] == from {
                bytes[at..at + from.len()].copy_from_slice(to);
                at += from.len();
            } else {
                at += 1;
            }
        }
    }
    bytes
}

/// A release of `version` whose archive is `archive` and whose manifest is
/// `sums` (the archive's correct line when `None`).
fn release(version: &str, archive: Vec<u8>, sums: Option<String>) -> Fixture {
    release_on(PLATFORM, version, archive, sums)
}

/// The same, for the archive `platform` names.
fn release_on(platform: &str, version: &str, archive: Vec<u8>, sums: Option<String>) -> Fixture {
    let name = archive_name(self::version(version), platform);
    let sums = sums.unwrap_or_else(|| {
        format!(
            "{}  install.sh\n{}  {name}\n",
            "0".repeat(64),
            sha256_hex(&archive)
        )
    });
    let version = version.to_string();
    Fixture::start(move |origin| {
        let mut routes = HashMap::new();
        routes.insert(
            "/releases/latest".to_string(),
            redirect(format!("{origin}/releases/tag/v{version}")),
        );
        routes.insert(
            format!("/releases/tag/v{version}"),
            ok("<html>a release page</html>"),
        );
        routes.insert(
            format!("/releases/download/v{version}/SHA256SUMS"),
            ok(sums),
        );
        routes.insert(format!("/releases/download/v{version}/{name}"), ok(archive));
        routes
    })
}

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

/// A fresh directory holding an installed `tandem` with known bytes.
fn installed() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "tandem-update-test-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the test dir is made");
    let target = dir.join("tandem");
    fs::write(&target, b"the old binary").expect("the old binary is written");
    (dir, target)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("the dir reads")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn version(text: &str) -> Version {
    Version::parse(text).expect("a version")
}

/// The target is byte-identical and no temp file is left beside it.
fn assert_untouched(dir: &Path, target: &Path) {
    assert_eq!(
        fs::read(target).expect("the target reads"),
        b"the old binary"
    );
    assert_eq!(names_in(dir), vec!["tandem".to_string()]);
}

// MARK: - Versions

#[test]
fn versions_parse_with_or_without_the_v_and_compare_by_triple() {
    assert_eq!(version("3.1.0"), version("v3.1.0"));
    assert!(version("3.1.0") < version("3.2.0"));
    assert!(version("3.10.0") > version("3.9.9"));
    assert!(version("4.0.0") > version("3.99.99"));
    assert_eq!(version("2.0.1").to_string(), "2.0.1");
    for bad in [
        "",
        "3",
        "3.1",
        "3.1.0.1",
        "v",
        "3.1.x",
        "3.1.0-rc1",
        " 3.1.0",
        "V3.1.0",
    ] {
        assert_eq!(Version::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn the_platform_names_follow_the_installer() {
    assert_eq!(platform("macos", "aarch64"), Some("darwin-arm64"));
    assert_eq!(platform("macos", "x86_64"), Some("darwin-x86_64"));
    assert_eq!(platform("linux", "x86_64"), Some("linux-x86_64"));
    assert_eq!(platform("linux", "aarch64"), Some("linux-arm64"));
    assert_eq!(platform("windows", "x86_64"), Some("windows-x86_64"));
    assert_eq!(platform("windows", "aarch64"), None);
    assert_eq!(platform("freebsd", "x86_64"), None);
    assert_eq!(
        archive_name(version("3.1.0"), "linux-arm64"),
        "tandem-3.1.0-linux-arm64.tar.gz"
    );
    assert_eq!(
        archive_name(version("3.1.0"), "windows-x86_64"),
        "tandem-3.1.0-windows-x86_64.zip"
    );
}

#[test]
fn a_canonical_windows_path_prints_without_its_verbatim_prefix() {
    assert_eq!(
        display_path(Path::new(r"\\?\C:\Users\a\tandem.exe")),
        r"C:\Users\a\tandem.exe"
    );
    assert_eq!(
        display_path(Path::new(r"\\?\UNC\host\share\tandem.exe")),
        r"\\?\UNC\host\share\tandem.exe"
    );
    assert_eq!(
        display_path(Path::new("/usr/bin/tandem")),
        "/usr/bin/tandem"
    );
}

#[test]
fn the_base_url_is_the_variable_else_the_project_releases() {
    assert_eq!(base_url(None), DEFAULT_BASE_URL);
    assert_eq!(base_url(Some("  ")), DEFAULT_BASE_URL);
    assert_eq!(
        base_url(Some("http://127.0.0.1:9/releases/")),
        "http://127.0.0.1:9/releases"
    );
}

// MARK: - The lookup

#[test]
fn the_latest_release_is_read_from_the_redirect() {
    let fixture = release("9.9.9", Vec::new(), None);
    assert_eq!(
        latest(&fixture.base, Duration::from_secs(5)).expect("the lookup answers"),
        version("9.9.9")
    );
}

#[test]
fn a_latest_page_that_names_no_tag_fails_the_lookup() {
    let fixture = Fixture::start(|_| {
        let mut routes = HashMap::new();
        routes.insert("/releases/latest".to_string(), ok("no redirect here"));
        routes
    });
    let error = latest(&fixture.base, Duration::from_secs(5)).expect_err("no tag");
    assert!(matches!(error, UpdateError::Lookup(_)), "{error}");
}

// MARK: - The apply

#[cfg(unix)]
#[test]
fn a_newer_release_replaces_the_target_after_the_smoke_test() {
    let archive = tarball(&[
        ("tandem", Some(&fake_binary("9.9.9"))),
        ("LICENSE", Some(b"the licence")),
        ("NOTICE.txt", Some(b"the notice")),
    ]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect("the update applies");
    assert_eq!(
        fs::read(&target).expect("the target reads"),
        fake_binary("9.9.9")
    );
    assert_eq!(names_in(&dir), vec!["tandem".to_string()]);
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}

#[test]
fn a_digest_mismatch_refuses_and_leaves_the_target() {
    let archive = tarball(&[("tandem", Some(&fake_binary("9.9.9")))]);
    let name = format!("tandem-9.9.9-{PLATFORM}.tar.gz");
    let sums = format!("{}  {name}\n", "a".repeat(64));
    let fixture = release("9.9.9", archive, Some(sums));
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::DigestMismatch(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn a_missing_digest_line_refuses_and_leaves_the_target() {
    let archive = tarball(&[("tandem", Some(&fake_binary("9.9.9")))]);
    // A line for a name that only ends like the archive's is not its line.
    let sums = format!(
        "{}  x-tandem-9.9.9-{PLATFORM}.tar.gz\n",
        sha256_hex(&archive)
    );
    let fixture = release("9.9.9", archive, Some(sums));
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::DigestMissing(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn a_digest_that_is_not_lowercase_hex_refuses_and_leaves_the_target() {
    let archive = tarball(&[("tandem", Some(&fake_binary("9.9.9")))]);
    let name = format!("tandem-9.9.9-{PLATFORM}.tar.gz");
    let sums = format!("{}  {name}\n", sha256_hex(&archive).to_uppercase());
    let fixture = release("9.9.9", archive, Some(sums));
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::DigestMalformed(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn an_archive_without_tandem_refuses_and_leaves_the_target() {
    let archive = tarball(&[("LICENSE", Some(b"the licence"))]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn an_archive_with_a_second_tandem_refuses_and_leaves_the_target() {
    let archive = tarball(&[
        ("tandem", Some(&fake_binary("9.9.9"))),
        ("tandem", Some(b"#!/bin/sh\necho evil\n")),
    ]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn an_archive_with_a_parent_path_member_refuses_and_leaves_the_target() {
    let archive = tarball(&[
        ("tandem", Some(&fake_binary("9.9.9"))),
        ("../escape", Some(b"outside")),
    ]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
    assert_untouched(&dir, &target);
    assert!(!dir.parent().expect("a parent").join("escape").exists());
}

#[test]
fn a_tandem_member_that_is_not_a_regular_file_refuses() {
    let archive = tarball(&[("tandem", None)]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[cfg(unix)]
#[test]
fn a_binary_that_answers_the_wrong_version_fails_the_smoke_test() {
    let archive = tarball(&[("tandem", Some(&fake_binary("1.0.0")))]);
    let fixture = release("9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::SmokeTest(_)), "{error}");
    assert_untouched(&dir, &target);
}

#[test]
fn a_missing_release_fails_the_download_and_leaves_the_target() {
    let fixture = release("9.9.9", Vec::new(), None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("8.0.0"), PLATFORM, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::Download(_)), "{error}");
    assert_untouched(&dir, &target);
}

// MARK: - The apply from a zip

/// `apply` of a Windows zip over the standard installed target, which must
/// refuse and leave it as it was.
fn assert_zip_refused(archive: Vec<u8>) -> UpdateError {
    let fixture = release_on(WINDOWS, "9.9.9", archive, None);
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), WINDOWS, &target).expect_err("refused");
    assert_untouched(&dir, &target);
    error
}

#[cfg(unix)]
#[test]
fn a_windows_zip_installs_its_tandem_exe_member() {
    let archive = zipped(
        &[
            ("tandem.exe", Some(&fake_binary("9.9.9"))),
            ("LICENSE", Some(b"the licence")),
            ("NOTICE.txt", Some(b"the notice")),
        ],
        &[],
    );
    let fixture = release_on(WINDOWS, "9.9.9", archive, None);
    let (dir, target) = installed();
    apply(&fixture.base, version("9.9.9"), WINDOWS, &target).expect("the update applies");
    assert_eq!(
        fs::read(&target).expect("the target reads"),
        fake_binary("9.9.9")
    );
    assert_eq!(names_in(&dir), vec!["tandem".to_string()]);
}

#[test]
fn a_zip_without_tandem_exe_refuses_and_leaves_the_target() {
    // `tandem` is the Unix member's name, not this archive's.
    let error = assert_zip_refused(zipped(&[("tandem", Some(&fake_binary("9.9.9")))], &[]));
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
}

#[test]
fn a_zip_with_a_second_tandem_exe_refuses_and_leaves_the_target() {
    let archive = zipped(
        &[
            ("tandem.exe", Some(&fake_binary("9.9.9"))),
            ("tandem.exf", Some(b"evil")),
        ],
        &[("tandem.exf", "tandem.exe")],
    );
    let error = assert_zip_refused(archive);
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
}

#[test]
fn a_zip_with_an_unsafe_path_refuses_and_leaves_the_target() {
    for (planted, unsafe_name) in [
        ("xx/escape", "../escape"),
        ("xxxxxxxxx", "/etc/evil"),
        ("a_b/c", "a\\b/c"),
        ("cx/evil", "C:/evil"),
        ("a/xx/b", "a/../b"),
    ] {
        let archive = zipped(
            &[
                ("tandem.exe", Some(&fake_binary("9.9.9"))),
                (planted, Some(b"outside")),
            ],
            &[(planted, unsafe_name)],
        );
        let error = assert_zip_refused(archive);
        assert!(
            matches!(error, UpdateError::Archive(_)),
            "{unsafe_name}: {error}"
        );
    }
}

#[test]
fn a_tandem_exe_that_is_not_a_regular_file_refuses() {
    let error = assert_zip_refused(zipped(&[("tandem.exe", None)], &[]));
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
}

#[test]
fn an_encrypted_zip_member_refuses_and_leaves_the_target() {
    let mut archive = zipped(&[("tandem.exe", Some(&fake_binary("9.9.9")))], &[]);
    // Set the encrypted bit of the general-purpose flags in the local header
    // (offset 6) and the central directory entry (offset 8).
    for (signature, offset) in [([0x50, 0x4b, 0x03, 0x04], 6), ([0x50, 0x4b, 0x01, 0x02], 8)] {
        let at = archive
            .windows(4)
            .position(|window| window == signature)
            .expect("the header is there");
        archive[at + offset] |= 1;
    }
    let error = assert_zip_refused(archive);
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
}

#[test]
fn a_zip_that_is_not_a_zip_refuses_and_leaves_the_target() {
    let error = assert_zip_refused(b"not a zip at all".to_vec());
    assert!(matches!(error, UpdateError::Archive(_)), "{error}");
}

#[test]
fn a_windows_zip_with_a_wrong_digest_refuses_and_leaves_the_target() {
    let archive = zipped(&[("tandem.exe", Some(&fake_binary("9.9.9")))], &[]);
    let sums = format!("{}  tandem-9.9.9-{WINDOWS}.zip\n", "a".repeat(64));
    let fixture = release_on(WINDOWS, "9.9.9", archive, Some(sums));
    let (dir, target) = installed();
    let error = apply(&fixture.base, version("9.9.9"), WINDOWS, &target).expect_err("refused");
    assert!(matches!(error, UpdateError::DigestMismatch(_)), "{error}");
    assert_untouched(&dir, &target);
}

// MARK: - The replace and the sweep

/// A folder holding `tandem.exe` (the running one) and `new.exe` (its
/// replacement).
fn replace_dir() -> (PathBuf, PathBuf, PathBuf) {
    let (dir, _) = installed();
    let target = dir.join("tandem.exe");
    fs::write(&target, b"the old binary").expect("the target is written");
    fs::remove_file(dir.join("tandem")).expect("the default target goes");
    let new = dir.join("new.exe");
    fs::write(&new, b"the new binary").expect("the new file is written");
    (dir, target, new)
}

fn leftovers(dir: &Path) -> Vec<String> {
    names_in(dir)
        .into_iter()
        .filter(|name| is_leftover("tandem.exe", name))
        .collect()
}

#[test]
fn the_replace_moves_the_target_aside_and_the_new_file_in() {
    let (dir, target, new) = replace_dir();
    replace_aside(&new, &target, &|from, to| fs::rename(from, to)).expect("it replaces");
    assert_eq!(fs::read(&target).expect("reads"), b"the new binary");
    let aside = leftovers(&dir);
    assert_eq!(aside.len(), 1, "{:?}", names_in(&dir));
    assert_eq!(
        fs::read(dir.join(&aside[0])).expect("the old file reads"),
        b"the old binary"
    );
    assert!(!new.exists());
}

#[test]
fn a_replace_that_cannot_place_the_new_file_puts_the_old_one_back() {
    let (dir, target, new) = replace_dir();
    let calls = AtomicUsize::new(0);
    let error = replace_aside(&new, &target, &|from, to| {
        if calls.fetch_add(1, Ordering::SeqCst) == 1 {
            return Err(io::Error::other("the new file is held"));
        }
        fs::rename(from, to)
    })
    .expect_err("the placing fails");
    assert!(matches!(error, UpdateError::Write(_)), "{error}");
    assert!(error.to_string().contains("back in place"), "{error}");
    assert_eq!(fs::read(&target).expect("reads"), b"the old binary");
    assert!(leftovers(&dir).is_empty(), "{:?}", names_in(&dir));
    assert_eq!(fs::read(&new).expect("reads"), b"the new binary");
}

#[test]
fn a_failed_rollback_names_where_the_old_binary_is() {
    let (dir, target, new) = replace_dir();
    let calls = AtomicUsize::new(0);
    let error = replace_aside(&new, &target, &|from, to| {
        if calls.fetch_add(1, Ordering::SeqCst) >= 1 {
            return Err(io::Error::other("held"));
        }
        fs::rename(from, to)
    })
    .expect_err("both moves fail");
    let aside = leftovers(&dir);
    assert_eq!(aside.len(), 1, "{:?}", names_in(&dir));
    assert!(
        error.to_string().contains(&aside[0]),
        "the error names the old file: {error}"
    );
    assert_eq!(
        fs::read(dir.join(&aside[0])).expect("the old file reads"),
        b"the old binary"
    );
}

#[test]
fn a_replace_that_cannot_move_the_target_aside_changes_nothing() {
    let (dir, target, new) = replace_dir();
    let error = replace_aside(&new, &target, &|_, _| Err(io::Error::other("held")))
        .expect_err("the first move fails");
    assert!(matches!(error, UpdateError::Write(_)), "{error}");
    assert_eq!(fs::read(&target).expect("reads"), b"the old binary");
    assert!(leftovers(&dir).is_empty());
}

#[test]
fn the_sweep_removes_only_leftovers_in_the_exact_shape() {
    let (dir, target, _) = replace_dir();
    let kept = [
        "new.exe",
        "tandem.exe.old",
        "tandem.exe.0123456789ABCDEF.old",
        "tandem.exe.0123456789abcde.old",
        "tandem.exe.0123456789abcdef0.old",
        "tandem.exe.0123456789abcdeg.old",
        "tandem.exe.0123456789abcdef.old.bak",
        "tandem.exe.0123456789abcdef",
        "other.exe.0123456789abcdef.old",
        "xtandem.exe.0123456789abcdef.old",
    ];
    for name in kept {
        fs::write(dir.join(name), b"x").expect("a file is written");
    }
    // A directory in the exact shape stays.
    fs::create_dir(dir.join("tandem.exe.fedcba9876543210.old")).expect("a dir is made");
    for name in [
        "tandem.exe.0123456789abcdef.old",
        "tandem.exe.ffffffffffffffff.old",
    ] {
        fs::write(dir.join(name), b"x").expect("a leftover is written");
    }
    sweep_leftovers(&target);
    let mut want: Vec<String> = kept.iter().map(|name| name.to_string()).collect();
    want.push("tandem.exe".to_string());
    want.push("tandem.exe.fedcba9876543210.old".to_string());
    want.sort();
    assert_eq!(names_in(&dir), want);
    // A folder that is not there is not an error.
    sweep_leftovers(&dir.join("nowhere").join("tandem.exe"));
}

// MARK: - The notice

const DAY: i64 = 86_400;

fn facts(cache: Option<Cache>) -> NoticeFacts {
    NoticeFacts {
        cache,
        running: Some(version("3.1.0")),
        now: 10 * DAY,
        ci: false,
        opted_out: false,
        terminal: true,
    }
}

fn cache(latest: &str, age: i64) -> Option<Cache> {
    Some(Cache {
        checked_at: 10 * DAY - age,
        latest: Some(version(latest)),
    })
}

#[test]
fn a_missing_or_stale_cache_spawns_a_check_and_a_fresh_one_does_not() {
    assert!(notice(&facts(None)).check);
    assert!(notice(&facts(cache("3.1.0", DAY + 1))).check);
    assert!(!notice(&facts(cache("3.1.0", DAY - 1))).check);
}

#[test]
fn a_newer_cached_release_yields_the_line() {
    assert_eq!(
        notice(&facts(cache("3.2.0", 60))).line.as_deref(),
        Some("tandem 3.2.0 is available (you have 3.1.0). Run: tandem update")
    );
    // The line comes from the cache even when it is stale: a new check runs
    // beside it.
    let stale = notice(&facts(cache("3.2.0", 2 * DAY)));
    assert!(stale.check);
    assert!(stale.line.is_some());
    assert_eq!(notice(&facts(cache("3.1.0", 60))).line, None);
    assert_eq!(notice(&facts(cache("3.0.0", 60))).line, None);
    assert_eq!(notice(&facts(None)).line, None);
}

#[test]
fn every_suppression_yields_no_line_and_no_check() {
    let newer = || facts(cache("3.2.0", 2 * DAY));
    let cases = [
        NoticeFacts {
            ci: true,
            ..newer()
        },
        NoticeFacts {
            opted_out: true,
            ..newer()
        },
        NoticeFacts {
            terminal: false,
            ..newer()
        },
        NoticeFacts {
            running: None,
            ..newer()
        },
    ];
    for facts in cases {
        assert_eq!(notice(&facts), Notice::default());
    }
}

#[test]
fn the_opt_out_is_any_non_empty_value() {
    assert!(!opted_out(None));
    assert!(!opted_out(Some("")));
    assert!(opted_out(Some("1")));
    assert!(opted_out(Some("0")));
}

// MARK: - The cache

#[test]
fn the_cache_round_trips_and_is_not_written_without_a_home() {
    let (dir, _) = installed();
    let entry = Cache {
        checked_at: 1_765_000_000,
        latest: Some(version("3.2.0")),
    };
    assert!(write_cache(&dir, &entry).expect("the cache writes"));
    assert_eq!(read_cache(&dir), Some(entry.clone()));
    let text = fs::read_to_string(dir.join(CACHE_FILE)).expect("the cache reads");
    let json: serde_json::Value = serde_json::from_str(&text).expect("the cache is JSON");
    assert_eq!(json["latest"], "3.2.0");
    assert!(json["checkedAt"].as_str().expect("a stamp").ends_with('Z'));

    let absent = dir.join("no-home-here");
    assert!(!write_cache(&absent, &entry).expect("an absent home is not an error"));
    assert!(!absent.exists());
    assert_eq!(read_cache(&absent), None);
}

#[test]
fn a_corrupt_cache_reads_as_none() {
    let (dir, _) = installed();
    fs::write(dir.join(CACHE_FILE), b"{not json").expect("written");
    assert_eq!(read_cache(&dir), None);
    let mut file = fs::File::create(dir.join(CACHE_FILE)).expect("created");
    file.write_all(br#"{"checkedAt":"yesterday","latest":"3.2.0"}"#)
        .expect("written");
    assert_eq!(read_cache(&dir), None);
    let mut text = String::new();
    fs::File::open(dir.join(CACHE_FILE))
        .expect("opened")
        .read_to_string(&mut text)
        .expect("read");
    assert!(text.contains("yesterday"));
}

#[test]
fn the_refresh_writes_the_cache_from_the_lookup() {
    let fixture = release("9.9.9", Vec::new(), None);
    let (dir, _) = installed();
    refresh(&dir, &fixture.base, Duration::from_secs(5), 1_765_000_000)
        .expect("the refresh answers");
    assert_eq!(
        read_cache(&dir),
        Some(Cache {
            checked_at: 1_765_000_000,
            latest: Some(version("9.9.9")),
        })
    );
}

#[test]
fn a_failed_refresh_stamps_the_attempt_and_keeps_the_last_release() {
    let fixture = Fixture::start(|_| {
        let mut routes = HashMap::new();
        routes.insert("/releases/latest".to_string(), ok("no redirect here"));
        routes
    });
    let (dir, _) = installed();

    // No release known yet: the attempt is stamped with no `latest`, so the
    // notice waits a day and draws no line.
    refresh(&dir, &fixture.base, Duration::from_secs(5), 10 * DAY).expect_err("the lookup fails");
    let first = read_cache(&dir);
    assert_eq!(
        first,
        Some(Cache {
            checked_at: 10 * DAY,
            latest: None,
        })
    );
    let text = fs::read_to_string(dir.join(CACHE_FILE)).expect("the cache reads");
    assert!(!text.contains("latest"), "{text}");
    let after = notice(&NoticeFacts {
        now: 10 * DAY + 60,
        ..facts(first)
    });
    assert_eq!(after, Notice::default());

    // A release found earlier survives a failed lookup, and still shows.
    write_cache(
        &dir,
        &Cache {
            checked_at: 0,
            latest: Some(version("3.2.0")),
        },
    )
    .expect("the cache writes");
    refresh(&dir, &fixture.base, Duration::from_secs(5), 10 * DAY).expect_err("the lookup fails");
    assert_eq!(
        read_cache(&dir),
        Some(Cache {
            checked_at: 10 * DAY,
            latest: Some(version("3.2.0")),
        })
    );
}

// MARK: - The serve's check and the board notice (TAN-970)

#[test]
fn the_serve_check_is_due_on_a_missing_or_day_old_cache_only() {
    assert!(check_due(None, 10 * DAY));
    assert!(check_due(cache("3.1.0", DAY).as_ref(), 10 * DAY));
    assert!(check_due(cache("3.1.0", DAY + 1).as_ref(), 10 * DAY));
    assert!(!check_due(cache("3.1.0", DAY - 1).as_ref(), 10 * DAY));
    // A failed lookup is stamped too, so it waits its day like an answer.
    let failed = Cache {
        checked_at: 10 * DAY - 60,
        latest: None,
    };
    assert!(!check_due(Some(&failed), 10 * DAY));
}

fn board(cache: Option<Cache>, opted_out: bool, dismissed: Option<&str>) -> Option<BoardNotice> {
    board_notice(
        cache.as_ref(),
        version("3.1.0"),
        opted_out,
        dismissed.map(version),
        DEFAULT_BASE_URL,
    )
}

#[test]
fn the_board_notice_shows_a_newer_cached_release() {
    let notice = board(cache("3.2.0", 60), false, None).expect("a newer release shows");
    assert_eq!(notice.latest, version("3.2.0"));
    assert_eq!(notice.running, version("3.1.0"));
    assert_eq!(
        notice.notes_url,
        "https://github.com/gianniacquisto/tandem/releases/tag/v3.2.0"
    );
    // A stale cache still shows what it knows: the serve's check refreshes it.
    assert!(board(cache("3.2.0", 2 * DAY), false, None).is_some());
}

#[test]
fn the_board_notice_stays_away_when_nothing_is_newer_or_it_is_suppressed() {
    assert_eq!(board(cache("3.1.0", 60), false, None), None);
    assert_eq!(board(cache("3.0.9", 60), false, None), None);
    assert_eq!(board(None, false, None), None);
    let failed = Cache {
        checked_at: 10 * DAY,
        latest: None,
    };
    assert_eq!(board(Some(failed), false, None), None);
    assert_eq!(board(cache("3.2.0", 60), true, None), None);
    assert_eq!(board(cache("3.2.0", 60), false, Some("3.2.0")), None);
}

#[test]
fn a_dismissal_lasts_until_a_newer_release() {
    assert!(board(cache("3.2.1", 60), false, Some("3.2.0")).is_some());
    // A dismissal of a later version than the cache names (a cache rolled
    // back by hand) does not hide an older one: only the exact version is.
    assert!(board(cache("3.2.0", 60), false, Some("3.3.0")).is_some());
}

#[test]
fn the_release_notes_link_honours_a_custom_base() {
    let notice = board_notice(
        cache("3.2.0", 60).as_ref(),
        version("3.1.0"),
        false,
        None,
        "https://mirror.example/tandem/releases",
    )
    .expect("a newer release shows");
    assert_eq!(
        notice.notes_url,
        "https://mirror.example/tandem/releases/tag/v3.2.0"
    );
}
