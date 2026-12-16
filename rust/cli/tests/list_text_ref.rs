//! `ticket list --text` finds a ticket by its ref or number as well as by words.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const BINARY: &str = env!("CARGO_BIN_EXE_tandem");

static NEXT_SANDBOX: AtomicUsize = AtomicUsize::new(0);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let serial = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("tandem-list-ref-{}-{serial}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the sandbox is creatable");
        Self { root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BINARY)
            .arg("--home")
            .arg(self.root.join("Home"))
            .args(args)
            .env("HOME", &self.root)
            .env("USERPROFILE", &self.root)
            .env_remove("TANDEM_HOME")
            .env_remove("OPENCODE_SESSION_ID")
            .output()
            .expect("the binary runs")
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("the verb answers JSON")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn list_text_finds_a_ticket_by_its_ref_and_by_its_number() {
    let sandbox = Sandbox::new();
    sandbox.json(&["project", "add", "--name", "Main"]);
    sandbox.json(&["ticket", "add", "--title", "first", "--project", "Main"]);
    let second = sandbox.json(&["ticket", "add", "--title", "second", "--project", "Main"]);
    let reference = second["ticket"]["ref"]
        .as_str()
        .or_else(|| second["ref"].as_str())
        .expect("the add answers the ref")
        .to_string();

    for text in [reference.clone(), reference.to_lowercase(), "2".to_string()] {
        let listed = sandbox.json(&["ticket", "list", "--text", &text, "--project", "Main"]);
        let rows = listed["tickets"].as_array().expect("the list has rows");
        assert_eq!(rows.len(), 1, "{text} names one ticket: {listed}");
        assert_eq!(rows[0]["title"], "second");
    }
}
