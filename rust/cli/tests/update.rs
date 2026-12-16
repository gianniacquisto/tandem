//! `tandem update` through the binary's own door (TAN-968), on a dev build:
//! the refusals, `--check` against a loopback release fixture, the usage
//! failure, and the notice staying silent off a terminal.
//!
//! The verb's replace needs a release-stamped binary, so it is covered at the
//! core seam (`rust/core/src/update/tests.rs`), where the apply takes its
//! target as a parameter, and end to end by `Scripts/test_update.ps1` in the
//! Windows build job. This suite adds the one thing only Windows can show:
//! replacing a `tandem.exe` that a `tandem serve` is running (TAN-969).

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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
    let installer = if cfg!(windows) {
        "install.ps1"
    } else {
        "install.sh"
    };
    assert!(stderr.contains(installer), "{stderr}");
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

// MARK: - Replacing a running binary

/// A loopback server answering each path from a table, `Connection: close`.
fn serve_routes(routes: HashMap<String, Vec<u8>>) -> String {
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
            let (status, body) = match routes.get(path) {
                Some(body) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &b"not found"[..]),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    format!("http://127.0.0.1:{port}/releases")
}

/// A `tandem serve` started from `exe`, killed when dropped.
struct RunningServe {
    child: std::process::Child,
    port: u16,
}

impl RunningServe {
    fn start(exe: &Path, home: &Path) -> Self {
        let mut command = Command::new(exe);
        command
            .arg("--home")
            .arg(home)
            .args(["serve", "--port", "0", "--host", "127.0.0.1"])
            .env("TANDEM_HOME", home)
            .env("TANDEM_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("the server starts");
        let mut output = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let mut line = String::new();
        output
            .read_line(&mut line)
            .expect("the listening line is readable");
        // The log goes to stdout; an undrained pipe would stall the server.
        std::thread::spawn(move || for _ in output.lines() {});
        let port = line
            .trim()
            .rsplit(':')
            .next()
            .and_then(|port| port.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("the server prints its address: {line:?}"));
        Self { child, port }
    }

    /// The status line of `GET /health`.
    fn health(&self) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("the server accepts");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .expect("the read timeout sets");
        let request = format!(
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            self.port
        );
        stream
            .write_all(request.as_bytes())
            .expect("the request is sent");
        let mut raw = String::new();
        stream.read_to_string(&mut raw).expect("the answer reads");
        raw.lines().next().unwrap_or("").to_string()
    }
}

impl Drop for RunningServe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn leftovers(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("the dir reads")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.starts_with("tandem.exe.") && name.ends_with(".old"))
        .collect()
}

/// Copy the binary to a scratch `tandem.exe`, run a serve from it, and apply a
/// zip of the same binary over it, twice. `old_files` is how many renamed-aside
/// leftovers each apply makes: one on Windows, none where the replace is the
/// single atomic rename.
fn replace_a_running_binary(old_files: usize) {
    let scratch = home();
    let exe = scratch.join("tandem.exe");
    fs::copy(BINARY, &exe).expect("the binary copies");
    let printed = Command::new(&exe)
        .arg("--version")
        .output()
        .expect("the copy runs");
    let printed = text(&printed.stdout);
    let version = tandem_core::update::Version::parse(
        printed
            .trim()
            .strip_prefix("tandem ")
            .expect("a version line"),
    )
    .expect("the version parses");

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("tandem.exe", options)
        .expect("a member starts");
    zip.write_all(&fs::read(BINARY).expect("the binary reads"))
        .expect("the member writes");
    let archive = zip.finish().expect("the zip finishes").into_inner();
    let name = tandem_core::update::archive_name(version, "windows-x86_64");
    let digest: String = {
        use sha2::{Digest, Sha256};
        Sha256::digest(&archive)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let mut routes = HashMap::new();
    routes.insert(
        format!("/releases/download/v{version}/SHA256SUMS"),
        format!("{digest}  {name}\n").into_bytes(),
    );
    routes.insert(format!("/releases/download/v{version}/{name}"), archive);
    let base = serve_routes(routes);

    let serve = RunningServe::start(&exe, &scratch.join("serve-home"));
    assert!(serve.health().contains("200"), "{}", serve.health());

    tandem_core::update::apply(&base, version, "windows-x86_64", &exe)
        .expect("the running binary is replaced");
    assert!(serve.health().contains("200"), "{}", serve.health());
    assert_eq!(
        leftovers(&scratch).len(),
        old_files,
        "{:?}",
        leftovers(&scratch)
    );
    let again = Command::new(&exe)
        .arg("--version")
        .output()
        .expect("it runs");
    assert_eq!(text(&again.stdout).trim(), printed.trim());

    // A second update does not trip over the first one's leftover.
    tandem_core::update::apply(&base, version, "windows-x86_64", &exe)
        .expect("a second update applies");
    assert!(serve.health().contains("200"), "{}", serve.health());
    assert_eq!(leftovers(&scratch).len(), old_files * 2);
}

#[cfg(windows)]
#[test]
fn a_running_tandem_exe_is_replaced_and_its_serve_keeps_answering() {
    replace_a_running_binary(1);
}

/// The same flow where the replace is one atomic rename, so the shared steps
/// (the zip, the digest, the smoke test, the serve) run on the builder's
/// machine too.
#[cfg(not(windows))]
#[test]
fn the_unix_replace_of_a_running_binary_leaves_no_leftover() {
    replace_a_running_binary(0);
}
