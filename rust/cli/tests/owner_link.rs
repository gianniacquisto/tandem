//! `tandem owner-link` through the built binary (ADR 0058).

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const BINARY: &str = env!("CARGO_BIN_EXE_tandem");

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "tandem-owner-link-{name}-{}-{serial}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("user")).expect("the sandbox is creatable");
        Self { root }
    }

    fn run(&self, args: &[&str], origin_env: Option<&str>, server: Option<&str>) -> Output {
        let mut command = Command::new(BINARY);
        command
            .arg("--home")
            .arg(self.root.join("home"))
            .env("HOME", self.root.join("user"))
            .env_remove("TANDEM_AGENT")
            .env_remove("TANDEM_SERVER")
            .env_remove("TANDEM_TOKEN")
            .env_remove("TANDEM_HOME")
            .env_remove("TANDEM_PUBLIC_ORIGIN")
            .stdin(Stdio::null());
        if let Some(origin) = origin_env {
            command.env("TANDEM_PUBLIC_ORIGIN", origin);
        }
        if let Some(server) = server {
            command.env("TANDEM_SERVER", server);
        }
        command.args(args).output().expect("the CLI runs")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn code_of(link: &str) -> &str {
    link.trim()
        .rsplit_once('#')
        .expect("the link has a fragment")
        .1
}

#[test]
fn the_link_takes_its_origin_from_the_flag() {
    let sandbox = Sandbox::new("flag");
    let output = sandbox.run(
        &["owner-link", "--origin", "https://board.example/"],
        Some("https://ignored.example"),
        None,
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    let link = text(&output.stdout);
    assert!(
        link.starts_with("https://board.example/login/owner#"),
        "{link}"
    );
    assert_eq!(code_of(&link).len(), 43);
    assert_eq!(link.trim().lines().count(), 1);
    let stderr = text(&output.stderr);
    assert!(stderr.contains("works once"), "{stderr}");
    assert!(stderr.contains("10 minutes"), "{stderr}");
    assert!(
        !stderr.contains(code_of(&link)),
        "the code never reaches stderr"
    );
}

#[test]
fn the_link_takes_its_origin_from_the_environment() {
    let sandbox = Sandbox::new("env");
    let output = sandbox.run(&["owner-link"], Some("https://env.example"), None);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(text(&output.stdout).starts_with("https://env.example/login/owner#"));
}

#[test]
fn without_an_origin_it_prints_the_bare_path_and_says_what_to_add() {
    let sandbox = Sandbox::new("bare");
    let output = sandbox.run(&["owner-link"], None, None);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(text(&output.stdout).starts_with("/login/owner#"));
    assert!(text(&output.stderr).contains("https address"));
}

#[test]
fn each_run_mints_a_new_code() {
    let sandbox = Sandbox::new("twice");
    let first = text(&sandbox.run(&["owner-link"], None, None).stdout);
    let second = text(&sandbox.run(&["owner-link"], None, None).stdout);
    assert_ne!(code_of(&first), code_of(&second));
}

#[test]
fn a_remote_target_refuses_it_by_name() {
    let sandbox = Sandbox::new("remote");
    let output = sandbox.run(&["owner-link"], None, Some("http://127.0.0.1:1"));
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("tandem owner-link"), "{stderr}");
    assert!(stderr.contains("no remote form"), "{stderr}");
}
