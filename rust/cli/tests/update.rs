//! `tandem update` through the binary's own door (TAN-968), on a dev build:
//! the refusals, `--check` against a loopback release fixture, the usage
//! failure, and the notice staying silent off a terminal.
//!
//! The replace itself needs a release-stamped binary; it is covered at the
//! core seam (`rust/core/src/update/tests.rs`), where the apply takes its
//! target as a parameter.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const BINARY: &str = env!("CARGO_BIN_EXE_tandem");

/// A loopback server whose `/releases/latest` redirects to `v<latest>`.
fn release_fixture(latest: &'static str) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a loopback port binds");
    let port = listener.local_addr().expect("a bound address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("a stream clones"));
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            loop {
                let mut header = String::new();
                match reader.read_line(&mut header) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if header == "\r\n" => break,
                    Ok(_) => {}
                }
            }
            let path = request.split(' ').nth(1).unwrap_or("");
            let answer = if path == "/releases/latest" {
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/releases/tag/v{latest}\r\n\
                     Content-Length: 0\r\nConnection: close\r\n\r\n"
                )
            } else {
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()
            };
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    format!("http://127.0.0.1:{port}/releases")
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh, existing home directory.
fn home() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "tandem-cli-update-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the home is made");
    dir
}

/// The binary with a clean environment: only the home and the fixture base.
fn tandem(home: &PathBuf, base: Option<&str>, args: &[&str]) -> Output {
    let mut command = Command::new(BINARY);
    command
        .env_clear()
        .env("HOME", home)
        .env("TANDEM_HOME", home)
        .args(args);
    if let Some(base) = base {
        command.env("TANDEM_BASE_URL", base);
    }
    keep_system_root(&mut command);
    command.output().expect("the binary runs")
}

/// Windows sockets do not start without `SystemRoot` (os error 10106), so a
/// cleared environment keeps it.
fn keep_system_root(command: &mut Command) {
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(unix)]
#[test]
fn update_refuses_on_a_dev_build() {
    if option_env!("TANDEM_VERSION").is_some() {
        return; // a release-stamped test build is not a dev build
    }
    let home = home();
    let output = tandem(&home, Some("http://127.0.0.1:1/releases"), &["update"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "{}", text(&output.stdout));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("built from source"), "{stderr}");
    assert!(stderr.contains("install.sh"), "{stderr}");
    assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
}

#[test]
fn update_check_reports_the_three_fields_and_exits_zero() {
    let home = home();
    let base = release_fixture("999.0.0");
    let output = tandem(&home, Some(&base), &["update", "--check"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let answer: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("--check prints JSON");
    assert_eq!(answer["current"], env!("CARGO_PKG_VERSION"));
    assert_eq!(answer["latest"], "999.0.0");
    assert_eq!(answer["updateAvailable"], true);
    assert_eq!(answer.as_object().expect("an object").len(), 3);
}

#[test]
fn update_check_says_no_update_when_the_latest_is_not_newer() {
    let home = home();
    let base = release_fixture("0.0.1");
    let output = tandem(&home, Some(&base), &["update", "--check"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let answer: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("--check prints JSON");
    assert_eq!(answer["updateAvailable"], false);
}

#[test]
fn update_check_exits_one_when_the_lookup_fails() {
    let home = home();
    let output = tandem(
        &home,
        Some("http://127.0.0.1:1/releases"),
        &["update", "--check"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        text(&output.stderr).contains("latest release"),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn update_refuses_by_name_under_a_remote_target() {
    let home = home();
    let mut command = Command::new(BINARY);
    command
        .env_clear()
        .env("HOME", &home)
        .env("TANDEM_HOME", &home)
        .env("TANDEM_SERVER", "http://127.0.0.1:1")
        .args(["update", "--check"]);
    keep_system_root(&mut command);
    let output = command.output().expect("the binary runs");
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("tandem update"), "{stderr}");
    assert!(stderr.contains("TANDEM_SERVER"), "{stderr}");
}

#[test]
fn a_bad_flag_or_version_is_a_usage_failure() {
    let home = home();
    for args in [
        &["update", "--frobnicate"][..],
        &["update", "--version", "three"][..],
        &["update", "--version", "3.1"][..],
    ] {
        let output = tandem(&home, Some("http://127.0.0.1:1/releases"), args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn update_help_prints_its_usage() {
    let home = home();
    let output = tandem(&home, None, &["update", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("tandem-cli update [--check] [--version <x.y.z>] [--force]"),
        "{stdout}"
    );
}

#[test]
fn a_verb_with_piped_stderr_prints_no_notice_and_writes_no_cache() {
    let home = home();
    // A stale-cache home and a newer release: only the terminal check stands
    // between this run and both a notice and a background check.
    let base = release_fixture("999.0.0");
    let output = tandem(&home, Some(&base), &["label", "list"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(
        !text(&output.stderr).contains("is available"),
        "{}",
        text(&output.stderr)
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!home.join("update-check.json").exists());
}

#[test]
fn a_leaked_check_variable_does_not_swallow_a_verb() {
    let home = home();
    let mut command = Command::new(BINARY);
    command
        .env_clear()
        .env("HOME", &home)
        .env("TANDEM_HOME", &home)
        .env("TANDEM_UPDATE_CHECK_CHILD", &home)
        .args(["label", "list"]);
    keep_system_root(&mut command);
    let output = command.output().expect("the binary runs");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(
        text(&output.stdout).contains("labels"),
        "{}",
        text(&output.stdout)
    );
}
