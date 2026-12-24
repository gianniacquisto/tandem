//! The workflows' `runner.os` conditions name an OS value.
//!
//! The OS context is `Linux`, `macOS` or `Windows`; `ubuntu-latest` is a runner
//! label, so `runner.os == 'ubuntu-latest'` is false on every job and the step
//! it guards is skipped everywhere. RET-91's retired-path scan lost its caller
//! when `app.yml` was deleted, and the guard restored in `ci.yml` was spelled
//! with the label: the check sat in the file and never ran (gate finding on
//! #431). A conditional is one line of config, so this reads the files.

use std::path::{Path, PathBuf};

fn workflows() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows")
}

/// Every quoted value compared with `runner.os` in one workflow file, in file
/// order.
fn os_values(text: &str) -> Vec<String> {
    let mut values = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        while let Some(at) = rest.find("runner.os") {
            rest = &rest[at + "runner.os".len()..];
            let Some(open) = rest.find('\'') else { break };
            let after = &rest[open + 1..];
            let Some(close) = after.find('\'') else { break };
            values.push(after[..close].to_string());
            rest = &after[close + 1..];
        }
    }
    values
}

#[test]
fn every_runner_os_condition_names_an_os_value() {
    let mut checked = 0;
    let entries = std::fs::read_dir(workflows()).expect("the workflow folder reads");
    for entry in entries {
        let path = entry.expect("the folder entry reads").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("yml") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("the workflow reads");
        for value in os_values(&text) {
            assert!(
                matches!(value.as_str(), "Linux" | "macOS" | "Windows"),
                "{}: `runner.os` is compared with {value:?}, a runner label, not an OS value, \
                 so the step is skipped on every job",
                path.display()
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 1,
        "the workflows still guard steps by the OS context ({checked} conditions read)"
    );
}

/// The job named `name` in `ci.yml`: its text from `  name:` to the next job.
fn ci_job(name: &str) -> String {
    let text = std::fs::read_to_string(workflows().join("ci.yml"))
        .expect("ci.yml reads")
        .replace("\r\n", "\n");
    let (_, rest) = text
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("ci.yml defines the `{name}` job"));
    let mut job = String::new();
    for line in rest.lines() {
        let next_job =
            line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':');
        if next_job {
            break;
        }
        job.push_str(line);
        job.push('\n');
    }
    job
}

const REPO_SCRIPTS: [&str; 6] = [
    "bash Scripts/check-retired-paths.sh",
    "bash Scripts/test_check_prose_dash.sh",
    "bash Scripts/check-prose-dash.sh",
    "bash Scripts/test_install.sh",
    "bash Scripts/test_dev.sh",
    "bash Scripts/test_check_serve.sh",
];

#[test]
fn repo_checks_runs_the_repo_scripts_on_ubuntu() {
    let job = ci_job("repo-checks");
    assert!(
        job.contains("runs-on: ubuntu-latest"),
        "repo-checks runs on Ubuntu"
    );
    assert!(
        job.contains("fetch-depth: 2"),
        "the em-dash check diffs HEAD^1..HEAD, so the checkout keeps one parent"
    );
    assert!(job.contains("persist-credentials: false"));
    for script in REPO_SCRIPTS {
        assert!(job.contains(script), "repo-checks runs `{script}`");
    }
    let text = std::fs::read_to_string(workflows().join("ci.yml")).expect("ci.yml reads");
    for script in REPO_SCRIPTS {
        assert_eq!(
            text.matches(script).count(),
            1,
            "`{script}` runs once, in repo-checks and no other job"
        );
    }
}

#[test]
fn the_test_job_runs_cargo_test_everywhere_and_clippy_on_macos() {
    let job = ci_job("test");
    let gates: Vec<_> = steps(&job)
        .into_iter()
        .filter(|(name, _)| name.starts_with("Gate:"))
        .collect();
    assert_eq!(gates.len(), 2, "the test job has two gate steps");
    assert!(gates[0].1.contains("run: cargo test"));
    assert!(
        gates[0].1.contains("if: env.GATES != 'false'\n"),
        "cargo test runs on every OS"
    );
    assert!(
        gates[1]
            .1
            .contains("run: cargo clippy --all-targets -- -D warnings")
    );
    assert!(
        gates[1].1.contains(
            "if: ${{ !cancelled() && matrix.os == 'macos-latest' && env.GATES != 'false' && steps.setup.outcome == 'success' }}"
        ),
        "clippy runs on macOS only, after failed tests too, but not after a failed setup"
    );
    assert!(
        !job.contains("fetch-depth"),
        "only repo-checks needs a deeper checkout"
    );
}

/// The `os:` matrix line of a `ci.yml` job.
fn os_matrix(name: &str) -> String {
    ci_job(name)
        .lines()
        .find(|line| line.trim_start().starts_with("os: ["))
        .unwrap_or_else(|| panic!("{name} has an `os` matrix"))
        .to_string()
}

/// macOS clippy lives in the `test` job (TAN-1009): neither lost nor run twice.
#[test]
fn macos_is_in_the_test_matrix_and_not_in_the_clippy_one() {
    assert!(os_matrix("test").contains("macos-latest"));
    assert!(!os_matrix("clippy").contains("macos"));
}

/// A docs-only PR reports `test (macos-latest)` from Ubuntu; any other filter
/// answer, an empty one included, takes macOS.
#[test]
fn a_docs_only_pr_takes_no_macos_runner() {
    assert!(ci_job("test").contains(
        "runs-on: ${{ matrix.os == 'macos-latest' && needs.changes.outputs.platform == 'false' && 'ubuntu-latest' || matrix.os }}\n"
    ));
}

/// macOS and Windows legs skip on docs-only changes through `platform`; Ubuntu
/// reads `code`, so it still runs cargo once (cargo tests read the docs).
#[test]
fn the_macos_and_windows_legs_skip_on_docs_and_ubuntu_never_does() {
    let ubuntu_or_platform = "GATES: ${{ matrix.os == 'ubuntu-latest' && needs.changes.outputs.code || needs.changes.outputs.platform }}";
    for name in ["clippy", "test"] {
        let job = ci_job(name);
        assert!(
            job.contains(ubuntu_or_platform),
            "{name}: Ubuntu reads `code`, the rest `platform`"
        );
        assert!(
            job.contains("enabled: ${{ env.GATES }}"),
            "{name}: setup follows the gate"
        );
        assert!(
            job.contains("if: env.GATES != 'false'"),
            "{name}: the step follows the gate"
        );
        for (step, body) in steps(&job) {
            if step.starts_with("Gate:") {
                assert!(
                    body.contains("env.GATES != 'false'"),
                    "{name}: `{step}` follows the gate"
                );
            }
        }
        assert!(
            !job.contains("\n    if:"),
            "{name}: the job never skips, so its name reports"
        );
    }
    let contention = ci_job("contention");
    assert!(contention.contains("GATES: ${{ needs.changes.outputs.platform }}"));
    assert!(contention.contains("env.GATES != 'false'"));
    let fmt = ci_job("fmt");
    assert!(
        fmt.contains("needs.changes.outputs.code != 'false'"),
        "fmt runs on Ubuntu, so reads `code`"
    );
    let changes = ci_job("changes");
    assert!(changes.contains("platform=$(bash Scripts/changed-paths.sh"));
    assert!(changes.contains("platform: ${{ steps.filter.outputs.platform }}"));
}

/// CUT-16 removed the renderer tree and the Node toolchain from `release.yml`.
/// TAN-482 added one Node job (`e2e`) in `ci.yml` for the Playwright browser
/// suite against `tandem serve`, so `release.yml` stays Cargo-only and `ci.yml`
/// invokes Node only inside the `e2e` job.
#[test]
fn only_the_e2e_job_in_ci_yml_invokes_node_or_npm() {
    let banned = [
        "actions/setup-node",
        "npm ci",
        "npm run",
        "npm test",
        "npm version",
        "npx ",
    ];
    let release = std::fs::read_to_string(workflows().join("release.yml")).expect("release.yml");
    for command in banned {
        assert!(
            !release.contains(command),
            "release.yml still runs `{command}`: the release pipeline is Cargo-only (CUT-16)"
        );
    }
    let rust = std::fs::read_to_string(workflows().join("ci.yml"))
        .expect("ci.yml")
        .replace("\r\n", "\n");
    let (before_e2e, e2e_and_after) = rust
        .split_once("\n  e2e:\n")
        .expect("ci.yml defines the `e2e` job (TAN-482)");
    for command in banned {
        assert!(
            !before_e2e.contains(command),
            "ci.yml invokes `{command}` outside the `e2e` job"
        );
    }
    for required in [
        "actions/setup-node",
        "npm ci",
        "playwright install --with-deps chromium firefox webkit",
        "npm test",
        "actions/upload-artifact",
    ] {
        assert!(
            e2e_and_after.contains(required),
            "the `e2e` job in ci.yml carries `{required}`"
        );
    }
}

/// TAN-482: the `e2e` job runs when the PR touches the static assets, templates,
/// `e2e/` or the workflow, and skips when it touches only docs or non-UI files.
#[cfg(not(windows))]
#[test]
fn the_e2e_filter_runs_for_static_assets_and_skips_unrelated_changes() {
    let dir = std::env::temp_dir().join(format!("tandem-e2e-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join("seed"), "x").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "seed"]);
    let script = repo_root().join("Scripts/changed-paths.sh");
    let allowlist = [
        "Resources/",
        "LICENSE",
        "docs/",
        "examples/",
        "Fixtures/",
        "README.md",
        "CONTRIBUTING.md",
        "GLOSSARY.md",
        "DESIGN.md",
        "CLA.md",
        "NOTICE.txt",
        "AGENTS.md",
    ];
    let answer = |event: &str| {
        let out = std::process::Command::new("bash")
            .arg(&script)
            .args(allowlist)
            .env("GITHUB_EVENT_NAME", event)
            .current_dir(&dir)
            .output()
            .expect("the script runs");
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let touch = |path: &str| {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, path).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", path]);
    };
    for skippable in [
        "docs/cli.md",
        "README.md",
        "CONTRIBUTING.md",
        "examples/AGENTS.md",
    ] {
        touch(skippable);
        assert_eq!(
            answer("pull_request"),
            "false",
            "{skippable} does not touch the static assets or served UI, so e2e skips"
        );
    }
    for trigger in [
        "rust/core/src/serve/static/tandem.js",
        "rust/core/templates/board.html",
        "e2e/tests/board.spec.js",
        ".github/workflows/ci.yml",
    ] {
        touch(trigger);
        assert_eq!(
            answer("pull_request"),
            "true",
            "{trigger} runs the e2e suite"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// One workflow step: its `name:` and every line that follows until the next
/// step, so a test can read what a named step actually runs.
fn steps(text: &str) -> Vec<(&str, String)> {
    let mut steps: Vec<(&str, String)> = Vec::new();
    let mut current: Option<(&str, String)> = None;
    for line in text.lines() {
        if let Some(name) = line.trim_start().strip_prefix("- name:") {
            if let Some(finished) = current.take() {
                steps.push(finished);
            }
            current = Some((name.trim().trim_matches('"'), String::new()));
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    if let Some(finished) = current.take() {
        steps.push(finished);
    }
    steps
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A workflow or action file, with LF line endings (a Windows checkout may
/// carry CRLF).
fn repo_text(path: &str) -> String {
    std::fs::read_to_string(repo_root().join(path))
        .unwrap_or_else(|error| panic!("{path} reads: {error}"))
        .replace("\r\n", "\n")
}

/// The job named `name` in one workflow: its text from `  name:` to the next job.
fn job_of(file: &str, name: &str) -> String {
    let text = repo_text(&format!(".github/workflows/{file}"));
    let (_, rest) = text
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("{file} defines the `{name}` job"));
    let mut job = String::new();
    for line in rest.lines() {
        let next_job =
            line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':');
        if next_job {
            break;
        }
        job.push_str(line);
        job.push('\n');
    }
    job
}

const BUILD_ARCHIVE: &str = ".github/actions/build-archive/action.yml";
const TARGETS_FILE: &str = ".github/release-targets.json";

/// The rows of the targets file: (os, target, ext, artifact, triple).
fn targets() -> Vec<[String; 5]> {
    let rows: serde_json::Value =
        serde_json::from_str(&repo_text(TARGETS_FILE)).expect("the targets file is JSON");
    rows.as_array()
        .expect("the targets file is a list")
        .iter()
        .map(|row| {
            ["os", "target", "ext", "artifact", "triple"].map(|key| {
                row[key]
                    .as_str()
                    .expect("every field is a string")
                    .to_string()
            })
        })
        .collect()
}

/// The release pipeline CUT-16 delivers: one archive per platform from one
/// matrix job, whose rows are the targets file's and whose steps are the
/// build-archive action's. Adding a target is one row in that file.
#[test]
fn the_release_workflow_builds_five_platform_archives() {
    let rows = targets();
    let expected = [
        ["macos-latest", "darwin-arm64", "tar.gz", "macos", ""],
        [
            "macos-latest",
            "darwin-x86_64",
            "tar.gz",
            "macos-x86_64",
            "x86_64-apple-darwin",
        ],
        [
            "ubuntu-latest",
            "linux-x86_64",
            "tar.gz",
            "linux",
            "x86_64-unknown-linux-musl",
        ],
        [
            "ubuntu-24.04-arm",
            "linux-arm64",
            "tar.gz",
            "linux-arm64",
            "aarch64-unknown-linux-musl",
        ],
        ["windows-latest", "windows-x86_64", "zip", "windows", ""],
    ];
    assert_eq!(rows, expected.map(|row| row.map(String::from)));

    let text = repo_text(".github/workflows/release.yml");
    assert_eq!(text.matches("\n  build:\n").count(), 1, "one `build` job");
    let build = job_of("release.yml", "build");
    assert!(build.contains("include: ${{ fromJSON(needs.targets.outputs.targets) }}"));
    assert!(build.contains("uses: ./.github/actions/build-archive"));
    assert!(job_of("release.yml", "targets").contains(TARGETS_FILE));
    for file in ["ci.yml", "release.yml"] {
        let workflow = repo_text(&format!(".github/workflows/{file}"));
        for row in &rows {
            assert!(
                !workflow.contains(&format!("target: {}", row[1])),
                "{file} restates the row of {}",
                row[1]
            );
        }
    }

    let stage = job_of("release.yml", "stage");
    assert!(
        stage.contains("needs: [targets, build]"),
        "`stage` waits for the builds"
    );
    assert!(stage.contains("Scripts/stage-release-assets.sh"));
    assert!(repo_text(BUILD_ARCHIVE).contains("cargo build --release -p tandem"));

    // `publish` names its assets itself, so they are held to the file here.
    let publish = job_of("release.yml", "publish");
    for [_, target, ext, ..] in &rows {
        let archive = format!("tandem-$version-{target}.{ext}");
        assert!(publish.contains(&archive), "publish uploads `{archive}`");
    }
}

/// The gate's finding on #433: the smoke steps ran the build tree, so a broken
/// tar or zip was caught only after a user downloaded it. The action must
/// extract the archive it just wrote and smoke the binary that archive carries:
/// the unix step in place, the Windows step through `Scripts/smoke-binary.ps1`.
#[test]
fn every_smoke_step_extracts_its_archive_and_runs_the_extracted_binary() {
    let text = repo_text(BUILD_ARCHIVE);
    let mut smoke_steps = 0;
    for (name, body) in steps(&text) {
        if !name.contains("Smoke:") {
            continue;
        }
        smoke_steps += 1;
        assert!(
            !body.contains("target/release") && !body.contains("target\\release"),
            "`{name}` smokes the build tree, not the archive the tag publishes"
        );
        if body.contains("smoke-binary.ps1") {
            assert!(
                body.contains("dist"),
                "`{name}` does not read the archive the job packaged into dist"
            );
            continue;
        }
        assert!(
            body.contains("tar -xzf"),
            "`{name}` does not extract the archive before it smokes it"
        );
        assert!(
            body.contains("dist/tandem-$version-${{ inputs.target }}."),
            "`{name}` does not read the archive the job packaged into dist"
        );
        assert!(
            body.contains("$smoke/tandem"),
            "`{name}` does not run the binary the archive carried"
        );
    }
    assert_eq!(
        smoke_steps, 2,
        "the action smokes each archive kind ({smoke_steps} smoke steps read)"
    );
    let script = repo_text("Scripts/smoke-binary.ps1");
    assert!(
        script.contains("Expand-Archive"),
        "the Windows smoke extracts the zip"
    );
    assert!(
        !script.contains("target\\release"),
        "the Windows smoke runs the extracted exe"
    );
}

/// The installer suites run where the archive they test is built: PowerShell
/// against the zip, and the shell suite on the arm64 Mac, whose BSD userland
/// no other job runs it on (TAN-987). Every step of the action names a shell.
#[test]
fn the_build_archive_action_runs_the_installer_suites() {
    let text = repo_text(BUILD_ARCHIVE);
    let steps = steps(&text);
    let body = |script: &str| {
        &steps
            .iter()
            .find(|(_, body)| body.contains(script))
            .unwrap_or_else(|| panic!("the action runs {script}"))
            .1
    };
    for script in ["Scripts/test_install.ps1", "Scripts/test_update.ps1"] {
        assert!(body(script).contains("if: inputs.ext == 'zip'"), "{script}");
        assert!(body(script).contains("shell: powershell\n"), "{script}");
    }
    assert!(body("bash Scripts/test_install.sh").contains("if: inputs.target == 'darwin-arm64'"));
    for (name, body) in &steps {
        assert!(body.contains("shell: "), "`{name}` names no shell");
    }
}

#[test]
fn release_runs_on_tags_and_dispatch_only() {
    let text = repo_text(".github/workflows/release.yml");
    assert!(
        text.contains("\non:\n  push:\n    tags: [\"v*\"]\n  workflow_dispatch:\n\n"),
        "the triggers are a v* tag and a dispatch"
    );
    assert!(!text.contains("pull_request"), "no pull request trigger");
    assert!(!text.contains("\n  changes:\n"), "no `changes` job");
    assert!(
        job_of("release.yml", "publish")
            .contains("\n    if: startsWith(github.ref, 'refs/tags/v')\n"),
        "publish runs on a v* tag alone, so never on a dispatch of a branch"
    );
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();
    assert_eq!(code.matches(": write").count(), 3, "only publish writes");
    assert_eq!(
        job_of("release.yml", "publish").matches(": write").count(),
        3
    );
}

/// `package` is the check `main` requires: a skipped job reports success to
/// branch protection, so it runs after a failed or skipped build and fails.
#[test]
fn ci_package_is_the_required_aggregator() {
    let build = ci_job("build");
    assert!(build.contains("name: build (${{ matrix.target }})"));
    assert!(build.contains("include: ${{ fromJSON(needs.changes.outputs.targets) }}"));
    assert!(build.contains("uses: ./.github/actions/build-archive"));
    assert!(build.contains("version: \"0.0.0\""));

    let job = ci_job("package");
    assert!(job.contains("name: package\n"));
    assert!(job.contains("needs: [changes, build]"));
    // The weekly run is `deny` alone: `build` is skipped there, so is this.
    assert!(job.contains("if: ${{ !cancelled() && github.event_name != 'schedule' }}"));
    assert!(job.contains("BUILD_RESULT: ${{ needs.build.result }}"));
    assert!(job.contains("Verify: the builds are green"));
    assert!(job.contains("contents: read"));
    assert!(!job.contains(": write"));
    assert!(job.contains("Scripts/stage-release-assets.sh 0.0.0 dist"));
    assert!(job.contains("-c SHA256SUMS"));
    assert!(job.contains("DEFAULT_VERSION=\\\"0.0.0\\\""));
}

/// The `run: |` block of the step named `name` in a job, unindented.
#[cfg(not(windows))]
fn run_block(job: &str, name: &str) -> String {
    let body = steps(job)
        .into_iter()
        .find(|(step, _)| *step == name)
        .unwrap_or_else(|| panic!("the job has the step `{name}`"))
        .1;
    let (_, block) = body.split_once("run: |\n").expect("a `run: |` block");
    let indent = block.len() - block.trim_start_matches(' ').len();
    block
        .lines()
        .take_while(|line| {
            line.is_empty() || line.len() - line.trim_start_matches(' ').len() >= indent
        })
        .map(|line| format!("{}\n", line.get(indent..).unwrap_or("")))
        .collect()
}

/// `package` fails on a build that did not succeed, and on a listed archive
/// that did not arrive.
#[cfg(not(windows))]
#[test]
fn package_fails_on_a_red_or_skipped_build_and_on_a_missing_archive() {
    let job = ci_job("package");
    let green = run_block(&job, "Verify: the builds are green");
    for (result, passes) in [
        ("success", true),
        ("failure", false),
        ("skipped", false),
        ("cancelled", false),
    ] {
        let status = std::process::Command::new("bash")
            .args(["-eo", "pipefail", "-c", &green])
            .env("BUILD_RESULT", result)
            .status()
            .expect("bash runs");
        assert_eq!(status.success(), passes, "build: {result}");
    }

    let present = run_block(&job, "Verify: every listed archive is present");
    let dir = scratch("tandem-package-archives");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    let list = serde_json::to_string(
        &serde_json::from_str::<serde_json::Value>(&repo_text(TARGETS_FILE)).unwrap(),
    )
    .unwrap();
    let passes = || {
        std::process::Command::new("bash")
            .args(["-eo", "pipefail", "-c", &present])
            .env("TARGETS", &list)
            .current_dir(&dir)
            .status()
            .expect("bash runs")
            .success()
    };
    for [_, target, ext, ..] in targets() {
        assert!(!passes(), "{target} is missing");
        std::fs::write(dir.join(format!("dist/tandem-0.0.0-{target}.{ext}")), "x").unwrap();
    }
    assert!(passes(), "all five arrived");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An empty scratch directory.
#[cfg(not(windows))]
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A commit in `dir` that writes `path`.
#[cfg(not(windows))]
fn commit(dir: &Path, path: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, format!("{path}\n")).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", path]);
}

#[cfg(not(windows))]
fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The `changes` job's `targets` step, run in `dir` for an event: the target
/// names it puts out.
#[cfg(not(windows))]
fn targets_step(dir: &Path, event: &str) -> Vec<String> {
    let script = run_block(&ci_job("changes"), "Which targets does the change build?");
    let output = dir.join(".git/github-output");
    let _ = std::fs::remove_file(&output);
    let status = std::process::Command::new("bash")
        .args(["-eo", "pipefail", "-c", &script])
        .env("GITHUB_EVENT_NAME", event)
        .env("GITHUB_OUTPUT", &output)
        .current_dir(dir)
        .status()
        .expect("bash runs");
    assert!(status.success(), "the step runs");
    let text = std::fs::read_to_string(&output).expect("the step writes an output");
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("targets="))
        .expect("`targets` is put out on one line");
    let rows: serde_json::Value = serde_json::from_str(line).expect("`targets` is JSON");
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row["target"].as_str().unwrap().to_string())
        .collect()
}

/// TAN-987: a pull request builds all five archives only when it touches what
/// packaging reads, and any doubt builds all five.
#[cfg(not(windows))]
#[test]
fn the_touches_paths_filter_builds_five_for_packaging_and_one_otherwise() {
    let dir = scratch("tandem-touches-paths");
    git(&dir, &["init", "-q"]);
    for file in ["Scripts/touches-paths.sh", TARGETS_FILE] {
        let to = dir.join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(repo_root().join(file), to).unwrap();
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "seed"]);
    let all: Vec<String> = targets().into_iter().map(|row| row[1].clone()).collect();
    let linux = vec!["linux-x86_64".to_string()];

    assert_eq!(targets_step(&dir, "pull_request"), all, "no parent");
    for path in [
        "rust/core/src/lib.rs",
        "docs/ci.md",
        ".github/workflows/ci.yml",
        "Cargo.toml",
    ] {
        commit(&dir, path);
        assert_eq!(targets_step(&dir, "pull_request"), linux, "{path}");
    }
    for path in [
        ".github/workflows/release.yml",
        ".github/release-targets.json.d",
        ".github/actions/build-archive/action.yml",
        ".github/actions/rust-setup/action.yml",
        "Scripts/install.sh",
        "Scripts/install.ps1",
        "Scripts/stage-release-assets.sh",
        "Scripts/smoke-binary.sh",
        "Scripts/smoke-binary.ps1",
        "Scripts/test_install.ps1",
        "Scripts/test_update.ps1",
        "Scripts/test_install.sh",
        "rust/Cargo.lock",
        "rust/rust-toolchain.toml",
        "rust/Cargo.toml",
        "rust/core/Cargo.toml",
        "rust/core/build.rs",
    ] {
        commit(&dir, path);
        let want = if path.ends_with(".d") { &linux } else { &all };
        assert_eq!(&targets_step(&dir, "pull_request"), want, "{path}");
    }
    assert_eq!(targets_step(&dir, "push"), linux, "outside a pull request");
    assert_eq!(targets_step(&dir, "workflow_dispatch"), linux);

    // A rename away from a packaging path still counts.
    git(&dir, &["mv", "Scripts/install.sh", "Scripts/setup.sh"]);
    git(&dir, &["commit", "-qm", "rename"]);
    assert_eq!(
        targets_step(&dir, "pull_request"),
        all,
        "a renamed installer"
    );
    git(&dir, &["commit", "-qm", "empty", "--allow-empty"]);
    assert_eq!(targets_step(&dir, "pull_request"), all, "an empty diff");

    // No script, no answer: all five.
    commit(&dir, "docs/a.md");
    std::fs::remove_file(dir.join("Scripts/touches-paths.sh")).unwrap();
    assert_eq!(targets_step(&dir, "pull_request"), all, "a missing script");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tag run restores a cache only from `main`, where Release never runs, and
/// the CI cache cost more than it saved (TAN-977, TAN-987).
#[test]
fn no_workflow_or_action_caches_cargo() {
    let mut pending = vec![repo_root().join(".github")];
    let mut read = 0;
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).expect("the folder reads") {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("yml" | "yaml")
            ) {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("the file reads");
            for banned in ["actions/cache", "cache-hit", "cache: \"false\""] {
                assert!(!text.contains(banned), "{}: `{banned}`", path.display());
            }
            read += 1;
        }
    }
    assert!(read >= 8, "the sweep read {read} files");
}

/// A filter must never let a change to a workflow, an action, `install.sh` or
/// the Rust tree skip its own gates, and a docs-only change must skip them.
/// The script runs on the Linux `changes` job; the Windows leg has no bash
/// contract to pin.
#[cfg(not(windows))]
#[test]
fn the_changed_paths_filter_runs_the_gates_for_code_and_skips_docs() {
    let dir = std::env::temp_dir().join(format!("tandem-changed-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join("seed"), "x").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "seed"]);
    let script = repo_root().join("Scripts/changed-paths.sh");
    let prefixes = ["Resources/", "LICENSE"];
    let answer = |event: &str| {
        let out = std::process::Command::new("bash")
            .arg(&script)
            .args(prefixes)
            .env("GITHUB_EVENT_NAME", event)
            .current_dir(&dir)
            .output()
            .expect("the script runs");
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let touch = |path: &str| {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, path).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", path]);
    };
    touch("Resources/pic.jpg");
    assert_eq!(
        answer("pull_request"),
        "false",
        "an allowlisted change skips"
    );
    touch("LICENSE");
    assert_eq!(
        answer("pull_request"),
        "false",
        "an exact allowlisted file skips"
    );
    for path in [
        "rust/core/src/lib.rs",
        "Scripts/install.sh",
        "Fixtures/f.json",
        ".github/workflows/ci.yml",
        ".github/actions/rust-setup/action.yml",
        "docs/a.md",
        "examples/skills/x.md",
        "README.md",
        "GLOSSARY.md",
        "NOTICE.txt",
        "AGENTS.md",
        "brand-new/dir/file",
    ] {
        touch(path);
        assert_eq!(answer("pull_request"), "true", "{path} runs the gates");
    }
    touch("docs/b.md");
    assert_eq!(
        answer("push"),
        "true",
        "a push is already filtered by `on.push.paths-ignore`"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The gates fail open (CUT-32): a `changes` output that is empty, because
/// `Scripts/changed-paths.sh` is missing or crashed, must still run them. So
/// no condition may demand `== 'true'`, and the setup action runs unless the
/// answer is exactly `false`.
#[test]
fn an_empty_changes_output_still_runs_the_gates() {
    let ci = std::fs::read_to_string(workflows().join("ci.yml")).expect("ci.yml reads");
    for output in ["code", "platform"] {
        assert!(
            !ci.contains(&format!("outputs.{output} == 'true'")),
            "a gate guarded on `== 'true'` is skipped when the script prints nothing"
        );
    }
    assert!(
        ci.contains("outputs.code != 'false'") && ci.contains("env.GATES != 'false'"),
        "the gates are guarded on `!= 'false'`"
    );
    assert!(
        !ci.contains("env.GATES == 'true'"),
        "no gate demands `true` of the combined answer"
    );
    let action = std::fs::read_to_string(repo_root().join(".github/actions/rust-setup/action.yml"))
        .expect("the setup action reads");
    assert!(
        !action.contains("inputs.enabled == 'true'")
            && action.contains("inputs.enabled != 'false'"),
        "the setup runs unless it is told `false`"
    );
}

/// The `platform` list gates the macOS and Windows legs: docs and examples skip
/// them, code, `Fixtures/` (tests read it as data) and `.github/` run them.
#[cfg(not(windows))]
#[test]
fn the_platform_filter_skips_docs_and_runs_code_fixtures_and_workflows() {
    let dir = std::env::temp_dir().join(format!("tandem-platform-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join("seed"), "x").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "seed"]);
    // The list `ci.yml`'s `changes` job passes, read from the file so the two cannot drift.
    let ci = std::fs::read_to_string(workflows().join("ci.yml")).expect("ci.yml reads");
    let line = ci
        .lines()
        .find(|line| line.contains("platform=$(bash Scripts/changed-paths.sh"))
        .expect("changes prints `platform`");
    let list = line
        .split("changed-paths.sh ")
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .expect("the list reads");
    let allowlist: Vec<&str> = list.split_whitespace().collect();
    assert!(
        !allowlist.contains(&"Fixtures/"),
        "tests read Fixtures/ as data"
    );
    let script = repo_root().join("Scripts/changed-paths.sh");
    let answer = || {
        let out = std::process::Command::new("bash")
            .arg(&script)
            .args(&allowlist)
            .env("GITHUB_EVENT_NAME", "pull_request")
            .current_dir(&dir)
            .output()
            .expect("the script runs");
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let touch = |path: &str| {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, path).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", path]);
    };
    for skippable in [
        "docs/ci.md",
        "examples/skills/x.md",
        "AGENTS.md",
        "README.md",
    ] {
        touch(skippable);
        assert_eq!(
            answer(),
            "false",
            "{skippable} skips the macOS and Windows legs"
        );
    }
    for runs in [
        "rust/core/src/lib.rs",
        "Fixtures/f.json",
        ".github/workflows/ci.yml",
    ] {
        touch(runs);
        assert_eq!(answer(), "true", "{runs} runs the macOS and Windows legs");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The script half of the pin: a missing script never answers `false`, and a
/// PR that deletes the script answers `true`. The script runs on the Linux
/// `changes` job; the Windows leg has no bash contract to pin.
#[cfg(not(windows))]
#[test]
fn a_missing_or_deleted_filter_script_never_answers_false() {
    // A missing script never prints `false` (it prints nothing, or on some
    // hosts an error), so the step's output is not `false` and the gates run.
    let out = std::process::Command::new("bash")
        .arg(repo_root().join("Scripts/no-such-changed-paths.sh"))
        .output()
        .expect("bash runs");
    assert_ne!(String::from_utf8_lossy(&out.stdout).trim(), "false");

    // A pull request that deletes the script is not on the allowlist, so the
    // script itself answers `true` for it.
    let dir = std::env::temp_dir().join(format!("tandem-deleted-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Scripts")).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join("Scripts/changed-paths.sh"), "x").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "seed"]);
    git(&["rm", "-q", "Scripts/changed-paths.sh"]);
    git(&["commit", "-qm", "delete the script"]);
    let out = std::process::Command::new("bash")
        .arg(repo_root().join("Scripts/changed-paths.sh"))
        .args(["Resources/", "LICENSE"])
        .env("GITHUB_EVENT_NAME", "pull_request")
        .current_dir(&dir)
        .output()
        .expect("the script runs");
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "true");
}

/// CUT-33: a moved tag must not run new code in a job that holds a token, so
/// every `uses:` names a 40-hex commit SHA, with the version in a comment.
#[test]
fn every_action_is_pinned_to_a_commit_sha() {
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(workflows()).expect("workflows dir reads") {
        let path = entry.unwrap().path();
        if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("yml" | "yaml")
        ) {
            files.push(path);
        }
    }
    for entry in std::fs::read_dir(repo_root().join(".github/actions")).expect("actions dir reads")
    {
        let dir = entry.unwrap().path();
        for name in ["action.yml", "action.yaml"] {
            if dir.join(name).is_file() {
                files.push(dir.join(name));
            }
        }
    }
    assert!(files.len() >= 4, "the sweep found only {files:?}");
    assert!(
        files.contains(
            &repo_root()
                .join(".github/actions")
                .join("build-archive")
                .join("action.yml")
        )
    );
    for path in files {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).expect("workflow reads");
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("uses:") else {
                continue;
            };
            // A local composite action lives in this tree, so the commit
            // under test is its pin.
            if rest.trim().starts_with("./") {
                continue;
            }
            let pin = rest.trim().split('@').nth(1).unwrap_or("");
            let sha = pin.split_whitespace().next().unwrap_or("");
            assert!(
                sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
                "{file}: `{}` is not pinned to a commit SHA",
                line.trim()
            );
        }
    }
}

/// CUT-33: the publish step never deletes a release, so `latest/download` is
/// never a 404 mid-run; and the audit job exists.
#[test]
fn the_publish_step_never_deletes_a_release_and_the_audit_runs() {
    let release = std::fs::read_to_string(workflows().join("release.yml")).expect("release.yml");
    assert!(
        !release.contains("gh release delete"),
        "release.yml deletes a release"
    );
    assert!(
        release.contains("gh release upload"),
        "re-cut uploads with --clobber"
    );
    assert!(
        release.contains("--clobber"),
        "re-cut uploads with --clobber"
    );
    assert!(
        release.contains("attest-build-provenance"),
        "archives are attested"
    );
    let rust = std::fs::read_to_string(workflows().join("ci.yml"))
        .expect("ci.yml")
        .replace("\r\n", "\n");
    assert!(rust.contains("cargo-deny-action"), "ci.yml runs cargo deny");
}

fn auto_merge() -> String {
    std::fs::read_to_string(workflows().join("dependabot-auto-merge.yml"))
        .expect("dependabot-auto-merge.yml")
        .replace("\r\n", "\n")
}

/// TAN-980: the auto-merge workflow runs on `pull_request` (never the base
/// context of `pull_request_target`) with a read-only token, for Dependabot only.
#[test]
fn the_dependabot_auto_merge_uses_pull_request_and_least_privilege() {
    let text = auto_merge();
    assert!(
        text.contains("\n  pull_request:"),
        "trigger is pull_request"
    );
    assert!(
        !text.contains("pull_request_target"),
        "never pull_request_target"
    );
    assert!(
        text.contains("\npermissions:\n  contents: read\n"),
        "top-level permissions are contents: read"
    );
    assert!(
        text.contains("github.event.pull_request.user.login == 'dependabot[bot]'"),
        "the job is gated on dependabot[bot]"
    );
    assert!(
        text.contains("github.event.pull_request.base.ref == 'main'"),
        "the job is gated on the main base"
    );
}

/// TAN-980: a group carrying a semver-major stays for a human, and the merge
/// is a merge commit, never squash or rebase.
#[test]
fn the_dependabot_auto_merge_skips_semver_major_and_merges_with_a_merge_commit() {
    let text = auto_merge();
    assert!(
        text.contains("update-type == 'version-update:semver-patch'")
            && text.contains("update-type == 'version-update:semver-minor'"),
        "the merge runs only for an allow-listed patch or minor"
    );
    assert!(
        !text.contains("!= 'version-update:semver-major'"),
        "no deny-list on major, which fails open on an empty update type"
    );
    assert!(
        text.contains("Not auto-merged"),
        "a skipped update leaves a step-summary line"
    );
    assert!(
        text.contains("gh pr merge --auto --merge"),
        "merges with a merge commit"
    );
    assert!(!text.contains("--squash") && !text.contains("--rebase"));
}

/// TAN-980: the App token never meets PR code, so any checkout drops credentials.
#[test]
fn the_dependabot_auto_merge_never_checks_out_with_credentials() {
    let text = auto_merge();
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.contains("actions/checkout") {
            let window = lines[i..lines.len().min(i + 8)].join("\n");
            assert!(
                window.contains("persist-credentials: false"),
                "a checkout keeps credentials"
            );
        }
    }
}

/// A workflow that is not valid YAML is a "workflow file issue" on GitHub: it
/// runs on every push with no jobs and never fires on its own trigger. A plain
/// scalar holding a colon and a space did exactly that to
/// `dependabot-auto-merge.yml` (TAN-980), so every workflow is parsed for real.
#[test]
fn every_workflow_file_is_valid_yaml() {
    let mut checked = 0;
    let entries = std::fs::read_dir(workflows()).expect("the workflow folder reads");
    for entry in entries {
        let path = entry.expect("the folder entry reads").path();
        if !matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("yml" | "yaml")
        ) {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("the workflow reads");
        if let Err(error) = yaml_rust::YamlLoader::load_from_str(&text) {
            panic!("{}: not valid YAML: {error}", path.display());
        }
        checked += 1;
    }
    assert!(
        checked >= 1,
        "the workflow folder still holds workflows ({checked} parsed)"
    );
}

/// TAN-1001: only a green cargo Dependabot merge on `main` is backported, by a
/// PR into the latest `release/X.Y`, so the checks are that branch's own.
#[test]
fn the_patch_backport_opens_a_pr_into_the_release_line() {
    let text = std::fs::read_to_string(workflows().join("patch-backport.yml"))
        .expect("patch-backport.yml")
        .replace("\r\n", "\n");
    for (needle, why) in [
        (
            "\n  workflow_run:\n    workflows: [CI]\n",
            "triggers on the ci.yml run",
        ),
        ("types: [completed]", "only a completed run"),
        ("branches: [main]", "only runs on main"),
        ("RUN_CONCLUSION\" = success", "only a green run"),
        (
            "RUN_EVENT\" = push",
            "only a push, never a pull request run",
        ),
        ("dependabot/cargo/*", "only cargo updates"),
        ("'dependabot[bot]'", "only Dependabot's own PR"),
        (
            "sh Scripts/patch-check.sh \"$sha\"",
            "a major merged by hand is not backported (TAN-988)",
        ),
        (
            "sh \"$tools/patch-apply.sh\" \"$SHA\" \"$START\" \"$BRANCH\"",
            "the tested script applies the change, from outside the older tree",
        ),
        ("base=\"release/$line\"", "one branch per minor version"),
        (
            "\"refs/tags/$PREV^{commit}:refs/heads/$BASE\"",
            "a new line starts at the release tag, not main's head",
        ),
        (
            "actions/create-github-app-token",
            "pushes use the App token",
        ),
        ("gh pr create --base \"$BASE\"", "the change lands by PR"),
        ("gh pr merge --auto --merge", "the PR merges itself"),
        (
            "is still open on $base",
            "two open backports would merge into an untested tree",
        ),
        (
            "[ \"$code\" -eq 0 ] || exit \"$code\"",
            "a real failure is not reported as a skip",
        ),
        (
            "if [ \"$((classic + rules))\" -eq 0 ]",
            "an unprotected branch never auto-merges untested",
        ),
        (
            "\npermissions:\n  contents: read\n",
            "top-level permissions are read-only",
        ),
        (
            "group: patch-backport\n  cancel-in-progress: false\n  queue: max",
            "a waiting run is not replaced (TAN-988)",
        ),
        ("workflow_dispatch:", "a manual dry run exists"),
        ("dry_run", "the dry run pushes nothing"),
    ] {
        assert!(
            text.contains(needle),
            "patch-backport.yml: {why} (missing {needle:?})"
        );
    }
    assert!(!text.contains("--force"), "no force push");
    assert!(
        !text.contains("\n  pull_request"),
        "the workflow never runs on a pull request, so it never meets PR code"
    );
    assert!(
        !text.contains("uses: ./.github/workflows/"),
        "main's gates never run on a release branch's tree (TAN-1001)"
    );
    // The PR's checks come from a trigger that names no base branch.
    let gates = repo_text(".github/workflows/ci.yml");
    let after = gates
        .split("\n  pull_request:\n")
        .nth(1)
        .expect("ci.yml runs on pull requests");
    assert!(
        !after.starts_with("    "),
        "ci.yml runs on a PR into any branch"
    );
}

/// TAN-1001: the tag job runs from `main` on a schedule. A release branch's
/// older tree may not hold the file, and GitHub blocks `pull_request_target`
/// in public repositories by default.
#[test]
fn the_patch_tag_runs_from_main_and_tags_only_merged_backports() {
    let text = std::fs::read_to_string(workflows().join("patch-tag.yml"))
        .expect("patch-tag.yml")
        .replace("\r\n", "\n");
    for (needle, why) in [
        (
            "\non:\n  schedule:\n    - cron: \"23 * * * *\"\n  workflow_dispatch:\n\npermissions:",
            "only triggers that read the file from main",
        ),
        (".merged_at != null", "only a merged PR"),
        (".merge_commit_sha == $sha", "only that PR's own merge"),
        (".head.repo.full_name == $repo", "never a fork's"),
        ("startswith(\"backport/\")", "only a backport"),
        (
            "sh Scripts/patch-tag.sh \"$sha\" \"$base\" 2>\"$why\"",
            "counts the tag, with stderr kept out of its name",
        ),
        (
            "\"$SHA:refs/tags/$TAG\"",
            "tags the commit that was checked",
        ),
        (
            "actions/create-github-app-token",
            "the tag push starts release.yml",
        ),
        (
            "group: patch-tag\n  cancel-in-progress: false\n",
            "two runs cannot push the same tag",
        ),
        (
            "\npermissions:\n  contents: read\n",
            "top-level permissions are read-only",
        ),
    ] {
        assert!(
            text.contains(needle),
            "patch-tag.yml: {why} (missing {needle:?})"
        );
    }
    assert_eq!(text.matches("actions/checkout@").count(), 1);
    assert_eq!(text.matches("\n          ref: main\n").count(), 1);
    assert!(text.contains("persist-credentials: false"));
    for unsafe_use in [
        "git checkout",
        "git switch",
        "cargo ",
        "--force",
        "uses: ./",
    ] {
        assert!(!text.contains(unsafe_use), "patch-tag.yml: `{unsafe_use}`");
    }
}

/// TAN-988: a patch tag sits on an older tree, so the Release run there writes
/// its notes with that tree's script. `main`'s script rewrites them.
#[test]
fn the_patch_notes_are_rewritten_from_main_after_the_release() {
    let text = std::fs::read_to_string(workflows().join("patch-notes.yml"))
        .expect("patch-notes.yml")
        .replace("\r\n", "\n");
    for (needle, why) in [
        (
            "\n  workflow_run:\n    workflows: [Release]\n    types: [completed]\n",
            "triggers on a completed Release run",
        ),
        (
            "github.event.workflow_run.conclusion == 'success'",
            "only a published release",
        ),
        ("ref: main", "the script is main's, not the tag's"),
        ("(cherry picked from commit ", "only a patch tag"),
        (
            "sh Scripts/release-notes.sh \"$TAG\"",
            "regenerates the notes",
        ),
        (
            "gh release edit \"$TAG\"",
            "edits the release, never recreates it",
        ),
        ("No notes rewrite", "a skip leaves a summary line"),
        (
            "\npermissions:\n  contents: read\n",
            "top-level permissions are read-only",
        ),
        ("persist-credentials: false", "the checkout keeps no token"),
    ] {
        assert!(
            text.contains(needle),
            "patch-notes.yml: {why} (missing {needle:?})"
        );
    }
    assert!(!text.contains("pull_request:"), "never runs on PR code");
}

/// TAN-983: every published release, manual or automatic, is followed by a
/// self-merging PR that pins the plugin to its tag. It runs off the Release
/// run, so the App secret never meets a pull request run.
#[test]
fn the_pin_plugin_runs_after_a_successful_tag_release_with_the_app_token() {
    let text = std::fs::read_to_string(workflows().join("pin-plugin.yml"))
        .expect("pin-plugin.yml")
        .replace("\r\n", "\n");
    let release = std::fs::read_to_string(workflows().join("release.yml"))
        .expect("release.yml")
        .replace("\r\n", "\n");
    assert!(
        release.starts_with("name: Release\n"),
        "the name the pin waits on"
    );
    for (needle, why) in [
        (
            "\n  workflow_run:\n    workflows: [Release]\n    types: [completed]\n",
            "triggers on a completed Release run",
        ),
        (
            "github.event.workflow_run.conclusion == 'success'",
            "a failed release opens no PR",
        ),
        (
            "github.event.workflow_run.event == 'push'",
            "a pull request or dispatch run opens no PR",
        ),
        (
            "^v[0-9]+\\.[0-9]+\\.[0-9]+$",
            "only a release tag is pinned",
        ),
        (
            "actions/create-github-app-token",
            "writes use the App token",
        ),
        ("ref: main", "the pin branch starts at main"),
        ("persist-credentials: false", "the checkout keeps no token"),
        ("Scripts/pin-check.sh", "the pin never moves backwards"),
        (
            "Scripts/pin-plugin.sh \"$VERSION\"",
            "the one writer of the ref",
        ),
        (
            "branch=\"pin-plugin/$version\"",
            "outside the protected release/* lines",
        ),
        (
            "\n    concurrency:\n      group: pin-plugin\n",
            "only the pin job queues, so a skipped run cancels no tag run",
        ),
        ("--state all", "a re-run opens no second PR"),
        ("gh pr merge --auto --merge", "the pin PR merges itself"),
        (
            "\npermissions:\n  contents: read\n",
            "top-level permissions are read-only",
        ),
    ] {
        assert!(
            text.contains(needle),
            "pin-plugin.yml: {why} (missing {needle:?})"
        );
    }
    assert!(!text.contains("--force"), "no force push");
    assert!(
        !text.contains("\n  pull_request"),
        "the workflow never runs on a pull request"
    );
    assert!(
        !text.contains("> .claude-plugin") && !text.contains("sed -") && !text.contains("\"ref\":"),
        "the workflow never edits the manifest itself"
    );
}

/// TAN-1007: the retry workflow holds `actions: write`, so it is pinned down:
/// its permissions and no more, no secret, no code but `main`'s. A finished CI
/// or Release run starts it (TAN-1010), and that run's conclusion is all it may
/// read of the event: a fork chooses the rest.
#[test]
fn the_retry_workflow_holds_only_what_a_rerun_needs() {
    let text = std::fs::read_to_string(workflows().join("retry-no-runner.yml"))
        .expect("retry-no-runner.yml reads")
        .replace("\r\n", "\n");
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(
        code.contains("\npermissions:\n  contents: read\n\n"),
        "the top level only reads"
    );
    assert!(
        code.contains(
            "\n    permissions:\n      contents: read\n      actions: write\n      \
             checks: read\n      pull-requests: read\n    steps:\n"
        ),
        "the one job holds exactly these rights"
    );
    assert_eq!(code.matches("permissions:").count(), 2);
    assert_eq!(code.matches(": write").count(), 1);
    for banned in ["secrets.", "pull_request", "download-artifact"] {
        // `pull-requests: read` is a permission; `pull_request` is a trigger.
        assert!(
            !code.contains(banned),
            "retry-no-runner.yml uses `{banned}`"
        );
    }
    assert!(
        code.contains(
            "\n  workflow_run:\n    workflows: [CI, Release]\n    types: [completed]\n  \
             workflow_dispatch:\n"
        ),
        "a finished CI or Release run starts a sweep"
    );
    assert!(
        code.contains("\n  schedule:\n"),
        "the schedule stays as a backup"
    );
    assert!(
        code.contains(
            "\n    if: github.event_name != 'workflow_run' || \
             github.event.workflow_run.conclusion == 'failure'\n"
        ),
        "a finished run starts the job only when it failed"
    );
    // A workflow-level group would let a run that skips the job replace a
    // waiting sweep.
    assert!(
        code.contains(
            "\n    concurrency:\n      group: retry-no-runner\n      \
             cancel-in-progress: false\n"
        ),
        "only a sweep takes the group"
    );
    assert_eq!(code.matches("concurrency:").count(), 1);
    let rest = code.replace("github.event.workflow_run.conclusion", "");
    let rest = rest.replace("github.event_name", "");
    assert!(
        !rest.contains("github.event") && !rest.contains("toJSON("),
        "nothing of the event is read but the conclusion"
    );
    assert_eq!(code.matches("uses:").count(), 1, "one action, the checkout");
    assert!(code.contains("uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"));
    assert!(code.contains("ref: main\n"), "it checks out `main` alone");
    assert!(code.contains("persist-credentials: false"));
    assert!(code.contains("run: sh Scripts/retry-no-runner.sh\n"));
}

/// The top-level `concurrency:` block of `ci.yml`: its text from the key to the
/// next top-level key.
fn ci_concurrency() -> String {
    let text = std::fs::read_to_string(workflows().join("ci.yml"))
        .expect("ci.yml reads")
        .replace("\r\n", "\n");
    let (_, rest) = text
        .split_once("\nconcurrency:\n")
        .expect("ci.yml has a top-level concurrency block");
    let mut block = String::new();
    for line in rest.lines() {
        if !line.is_empty() && !line.starts_with(' ') {
            break;
        }
        block.push_str(line);
        block.push('\n');
    }
    block
}

/// A push to `main` has its own concurrency group, so a waiting push run is
/// never replaced by a newer push (TAN-989). Only a pull request shares a
/// group per ref and cancels its older run.
#[test]
fn ci_runs_on_main_never_share_a_concurrency_group() {
    let block = ci_concurrency();
    let group = block
        .lines()
        .find(|line| line.trim_start().starts_with("group:"))
        .expect("the concurrency block names a group");
    assert!(
        group.contains(
            "${{ github.workflow }}-${{ github.event_name == 'pull_request' && github.ref || github.run_id }}"
        ),
        "a non-PR run must key its group on its run id, not the shared ref: {group}"
    );
    let cancel = block
        .lines()
        .find(|line| line.trim_start().starts_with("cancel-in-progress:"))
        .expect("the concurrency block sets cancel-in-progress");
    assert!(
        cancel.contains("${{ github.event_name == 'pull_request' }}"),
        "only a pull request run cancels the older run: {cancel}"
    );
}
