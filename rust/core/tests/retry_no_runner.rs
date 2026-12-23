//! TAN-1007: `Scripts/retry-no-runner.sh` re-runs the jobs GitHub never gave a
//! runner. The script runs as a child process with a stub `gh` first on `PATH`,
//! which serves JSON by endpoint and records every call. The job and annotation
//! fixtures are trimmed from real runs.

// The script runs on the Linux runner; the Windows `test` leg has no POSIX `sh`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

const REPO: &str = "o/r";
const HEAD: &str = "a094ceddefa301cfd7cef0182a332da77bee487c";
const VERIFY: &str = "Verify: the builds are green";

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/retry_no_runner")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture reads"))
        .expect("the fixture parses")
}

/// The jobs of a real `release.yml` attempt: `build (darwin-x86_64)` got no
/// runner and `release` failed on it.
fn release_jobs() -> Vec<Value> {
    fixture("release_jobs.json")["jobs"]
        .as_array()
        .unwrap()
        .clone()
}

/// The jobs of a real `ci.yml` attempt, with `test (macos-latest)` as the one
/// job that got no runner.
fn ci_jobs() -> Vec<Value> {
    let mut jobs = fixture("ci_jobs.json")["jobs"].as_array().unwrap().clone();
    succeed(&mut jobs, "clippy (macos-latest)");
    jobs
}

fn job<'a>(jobs: &'a mut [Value], name: &str) -> &'a mut Value {
    jobs.iter_mut()
        .find(|job| job["name"] == name)
        .unwrap_or_else(|| panic!("the fixture has `{name}`"))
}

fn id(jobs: &mut [Value], name: &str) -> u64 {
    job(jobs, name)["id"].as_u64().unwrap()
}

fn succeed(jobs: &mut [Value], name: &str) {
    let job = job(jobs, name);
    job["conclusion"] = json!("success");
    job["runner_name"] = json!("GitHub Actions 1");
}

fn fail(jobs: &mut [Value], name: &str, step: &str) {
    let job = job(jobs, name);
    job["conclusion"] = json!("failure");
    job["runner_name"] = json!("GitHub Actions 1");
    job["steps"] = json!([{"name": step, "conclusion": "failure"}]);
}

fn run(id: u64, event: &str, branch: &str) -> Value {
    json!({
        "id": id,
        "run_number": id,
        "run_attempt": 1,
        "event": event,
        "status": "completed",
        "conclusion": "failure",
        "head_branch": branch,
        "head_sha": HEAD,
        "head_repository": {"full_name": REPO},
    })
}

fn open_pr(sha: &str) -> Value {
    json!([{"head": {"sha": sha, "repo": {"full_name": REPO}}}])
}

/// The stub's answers. The first route whose endpoint prefix matches wins, so a
/// case adds its own answer in front of the defaults.
struct Fake {
    dir: PathBuf,
    routes: Vec<(String, Option<Value>)>,
}

struct Outcome {
    ok: bool,
    stdout: String,
    summary: String,
    calls: Vec<String>,
}

impl Outcome {
    fn posts(&self) -> Vec<&str> {
        self.calls
            .iter()
            .filter_map(|call| {
                call.split_once("-X POST ")
                    .map(|(_, endpoint)| endpoint.trim())
            })
            .collect()
    }
}

impl Fake {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tandem-retry-no-runner-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        Fake {
            dir,
            routes: Vec::new(),
        }
    }

    fn on(&mut self, endpoint: &str, answer: Value) -> &mut Self {
        self.routes
            .push((format!("repos/{REPO}/{endpoint}"), Some(answer)));
        self
    }

    fn error(&mut self, endpoint: &str) -> &mut Self {
        self.routes.push((format!("repos/{REPO}/{endpoint}"), None));
        self
    }

    /// The failed runs of one workflow in the window.
    fn failed(&mut self, workflow: &str, runs: Vec<Value>) -> &mut Self {
        self.on(
            &format!("actions/workflows/{workflow}/runs?created="),
            json!({"workflow_runs": runs}),
        )
    }

    /// A run's jobs, with the "not acquired" annotation on every cancelled one.
    fn jobs(&mut self, run: u64, jobs: &[Value]) -> &mut Self {
        for job in jobs.iter().filter(|job| job["conclusion"] == "cancelled") {
            self.on(
                &format!("check-runs/{}/annotations", job["id"]),
                fixture("annotations_no_runner.json"),
            );
        }
        self.on(&format!("actions/runs/{run}/jobs?"), json!({"jobs": jobs}))
    }

    /// The run's PR is open at its head, and it is the newest run of that head.
    fn current_pr(&mut self, workflow: &str, run: &Value) -> &mut Self {
        self.on("pulls?state=open&head=", open_pr(HEAD)).on(
            &format!("actions/workflows/{workflow}/runs?head_sha="),
            json!({"workflow_runs": [run]}),
        )
    }

    fn sweep(&mut self, dry_run: bool) -> Outcome {
        // The workflows a case leaves out have no failed run.
        for workflow in ["ci.yml", "release.yml"] {
            self.failed(workflow, Vec::new());
        }
        let calls = self.dir.join("calls");
        let summary = self.dir.join("summary");
        let mut stub = String::from(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$STUB_CALLS\"\n\
             for arg in \"$@\"; do case $arg in repos/*) endpoint=$arg ;; esac; done\n\
             case \"$*\" in *'-X POST'*) exit 0 ;; esac\n\
             case $endpoint in\n",
        );
        for (n, (prefix, answer)) in self.routes.iter().enumerate() {
            let body = match answer {
                Some(answer) => {
                    let file = self.dir.join(format!("{n}.json"));
                    std::fs::write(&file, answer.to_string()).unwrap();
                    format!("cat '{}'", file.display())
                }
                None => "echo \"HTTP 500 ($endpoint)\" >&2; exit 1".to_string(),
            };
            stub.push_str(&format!("'{prefix}'*) {body} ;;\n"));
        }
        stub.push_str("*) echo \"unexpected call: $endpoint\" >&2; exit 1 ;;\nesac\n");
        let gh = self.dir.join("bin/gh");
        std::fs::write(&gh, stub).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();

        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Scripts/retry-no-runner.sh")
            .canonicalize()
            .expect("the script exists");
        let out = Command::new("sh")
            .arg(script)
            .current_dir(&self.dir)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.dir.join("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("GITHUB_REPOSITORY", REPO)
            .env("GITHUB_STEP_SUMMARY", &summary)
            .env("STUB_CALLS", &calls)
            .env("DRY_RUN", dry_run.to_string())
            .output()
            .expect("the script runs");
        Outcome {
            ok: out.status.success(),
            stdout: String::from_utf8(out.stdout).unwrap(),
            summary: std::fs::read_to_string(summary).unwrap_or_default(),
            calls: std::fs::read_to_string(calls)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect(),
        }
    }
}

/// A sweep over one PR run of `release.yml` with these jobs.
fn sweep_release_pr(label: &str, jobs: &[Value]) -> Outcome {
    let run = run(10, "pull_request", "board/x");
    Fake::new(label)
        .failed("release.yml", vec![run.clone()])
        .jobs(10, jobs)
        .current_pr("release.yml", &run)
        .sweep(false)
}

fn rerun_failed(run: u64) -> String {
    format!("repos/{REPO}/actions/runs/{run}/rerun-failed-jobs")
}

fn rerun_job(job: u64) -> String {
    format!("repos/{REPO}/actions/jobs/{job}/rerun")
}

#[test]
fn one_job_without_a_runner_reruns_the_failed_jobs_once() {
    let run = run(10, "pull_request", "board/x");
    let out = Fake::new("one")
        .failed("ci.yml", vec![run.clone()])
        .jobs(10, &ci_jobs())
        .current_pr("ci.yml", &run)
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_failed(10)]);
    assert_eq!(out.summary.lines().count(), 1, "{}", out.summary);
    assert!(out.summary.contains("run 10"), "{}", out.summary);
    assert!(out.summary.contains("attempt 1"), "{}", out.summary);
}

#[test]
fn the_release_knock_on_failure_is_not_a_real_one() {
    let out = sweep_release_pr("knock-on", &release_jobs());
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_failed(10)]);
}

#[test]
fn a_real_failure_beside_it_reruns_only_the_first_job_without_a_runner() {
    let mut jobs = fixture("ci_jobs.json")["jobs"].as_array().unwrap().clone();
    fail(&mut jobs, "deny", "Run cargo deny check");
    let first = id(&mut jobs, "test (macos-latest)");
    let run = run(10, "pull_request", "board/x");
    let out = Fake::new("mixed")
        .failed("ci.yml", vec![run.clone()])
        .jobs(10, &jobs)
        .current_pr("ci.yml", &run)
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_job(first)]);
}

/// A re-run of one job copies the other jobs into the new attempt under new
/// ids, without their annotations. The next sweep still knows the second job
/// got no runner.
#[test]
fn a_job_carried_into_a_later_attempt_is_still_known() {
    let mut jobs = release_jobs();
    fail(&mut jobs, "build (linux-arm64)", "Build the binary");
    let original = job(&mut jobs, "build (darwin-x86_64)").clone();
    let mut copy = original.clone();
    copy["id"] = json!(2);
    copy["run_attempt"] = json!(2);
    let mut all = jobs.clone();
    for job in &mut jobs {
        job["run_attempt"] = json!(2);
        if job["name"] == "build (darwin-x86_64)" {
            job["id"] = json!(2);
        }
    }
    all.extend(jobs);
    let mut run = run(10, "pull_request", "board/x");
    run["run_attempt"] = json!(2);
    let out = Fake::new("carried")
        .failed("release.yml", vec![run.clone()])
        .on("check-runs/2/annotations", json!([]))
        .on(
            &format!("check-runs/{}/annotations", original["id"]),
            fixture("annotations_no_runner.json"),
        )
        .on("actions/runs/10/jobs?", json!({"jobs": all}))
        .current_pr("release.yml", &run)
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_job(2)]);
}

#[test]
fn a_real_failure_alone_is_left_alone() {
    let mut jobs = ci_jobs();
    succeed(&mut jobs, "test (macos-latest)");
    fail(&mut jobs, "deny", "Run cargo deny check");
    let out = Fake::new("real")
        .failed("ci.yml", vec![run(10, "pull_request", "board/x")])
        .jobs(10, &jobs)
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), Vec::<&str>::new());
    assert!(out.summary.contains("Nothing to do"), "{}", out.summary);
}

#[test]
fn a_job_a_newer_push_cancelled_is_not_retried() {
    let superseded = fixture("job_superseded.json");
    let out = Fake::new("superseded")
        .failed("ci.yml", vec![run(10, "pull_request", "board/x")])
        .on(
            &format!("check-runs/{}/annotations", superseded["id"]),
            fixture("annotations_superseded.json"),
        )
        .on("actions/runs/10/jobs?", json!({"jobs": [superseded]}))
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), Vec::<&str>::new());
}

#[test]
fn five_attempts_are_the_limit() {
    let mut spent = run(10, "pull_request", "board/x");
    spent["run_attempt"] = json!(5);
    let out = Fake::new("cap")
        .failed("release.yml", vec![spent])
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), Vec::<&str>::new());
}

#[test]
fn a_stale_pull_request_run_is_never_revived() {
    let run_10 = run(10, "pull_request", "board/x");
    let cases = [
        ("older-head", open_pr("0000"), vec![run_10.clone()]),
        ("closed", json!([]), vec![run_10.clone()]),
        (
            "newer-run",
            open_pr(HEAD),
            vec![run(11, "pull_request", "board/x"), run_10.clone()],
        ),
    ];
    for (label, prs, runs_of_head) in cases {
        let out = Fake::new(label)
            .failed("release.yml", vec![run_10.clone()])
            .jobs(10, &release_jobs())
            .on("pulls?state=open&head=", prs)
            .on(
                "actions/workflows/release.yml/runs?head_sha=",
                json!({"workflow_runs": runs_of_head}),
            )
            .sweep(false);
        assert!(out.ok, "{label}: {}", out.summary);
        assert_eq!(out.posts(), Vec::<&str>::new(), "{label}");
        assert!(out.summary.contains("skipped"), "{label}: {}", out.summary);
    }
}

#[test]
fn main_waits_while_another_run_of_the_workflow_is_going() {
    for status in ["queued", "in_progress", "waiting", "pending"] {
        let mut other = run(11, "push", "main");
        other["status"] = json!(status);
        let out = Fake::new(&format!("main-{status}"))
            .failed("ci.yml", vec![run(10, "push", "main")])
            .jobs(10, &ci_jobs())
            .on(
                "actions/workflows/ci.yml/runs?branch=main",
                json!({"workflow_runs": [other]}),
            )
            .sweep(false);
        assert!(out.ok, "{}", out.summary);
        assert_eq!(out.posts(), Vec::<&str>::new(), "{status}");
    }
}

#[test]
fn main_takes_one_rerun_at_a_time() {
    let runs = vec![run(10, "push", "main"), run(11, "push", "main")];
    let out = Fake::new("main-one")
        .failed("ci.yml", runs.clone())
        .jobs(10, &ci_jobs())
        .jobs(11, &ci_jobs())
        .on(
            "actions/workflows/ci.yml/runs?branch=main",
            json!({"workflow_runs": runs}),
        )
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_failed(10)]);
}

#[test]
fn a_tag_run_is_retried_while_the_tag_names_its_commit() {
    let lightweight =
        json!([{"ref": "refs/tags/v1.0.0", "object": {"type": "commit", "sha": HEAD}}]);
    let annotated = json!([{"ref": "refs/tags/v1.0.0", "object": {"type": "tag", "sha": "abc"}}]);
    for (label, refs) in [("lightweight", lightweight), ("annotated", annotated)] {
        let out = Fake::new(label)
            .failed("release.yml", vec![run(10, "push", "v1.0.0")])
            .jobs(10, &release_jobs())
            .on("git/matching-refs/tags/v1.0.0", refs)
            .on("git/tags/abc", json!({"object": {"sha": HEAD}}))
            .sweep(false);
        assert!(out.ok, "{label}: {}", out.summary);
        assert_eq!(out.posts(), [rerun_failed(10)], "{label}");
    }
}

#[test]
fn a_deleted_or_moved_tag_is_never_published() {
    // `matching-refs` answers by prefix, so a longer tag is not this one.
    let deleted =
        json!([{"ref": "refs/tags/v1.0.0-rc1", "object": {"type": "commit", "sha": HEAD}}]);
    let moved = json!([{"ref": "refs/tags/v1.0.0", "object": {"type": "commit", "sha": "0000"}}]);
    for (label, refs) in [("deleted", deleted), ("moved", moved)] {
        let out = Fake::new(label)
            .failed("release.yml", vec![run(10, "push", "v1.0.0")])
            .jobs(10, &release_jobs())
            .on("git/matching-refs/tags/v1.0.0", refs)
            .sweep(false);
        assert!(out.ok, "{label}: {}", out.summary);
        assert_eq!(out.posts(), Vec::<&str>::new(), "{label}");
        assert!(out.summary.contains("skipped"), "{label}: {}", out.summary);
    }
}

#[test]
fn a_branch_name_a_fork_chose_stays_data() {
    let branch = "a b\"c'd$(touch pwned)&x=1";
    let run = run(10, "pull_request", branch);
    let mut fake = Fake::new("hostile");
    let out = fake
        .failed("release.yml", vec![run.clone()])
        .jobs(10, &release_jobs())
        .current_pr("release.yml", &run)
        .sweep(false);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), [rerun_failed(10)]);
    let asked = "pulls?state=open&head=o%3Aa%20b%22c%27d%24%28touch%20pwned%29%26x%3D1&";
    assert!(
        out.calls.iter().any(|call| call.contains(asked)),
        "{:?}",
        out.calls
    );
    assert!(!fake.dir.join("pwned").exists(), "the name was executed");
    for said in [&out.summary, &out.stdout] {
        assert!(!said.contains("pwned"), "the branch name was printed");
    }
}

#[test]
fn a_dry_run_prints_the_plan_and_writes_nothing() {
    let run = run(10, "pull_request", "board/x");
    let out = Fake::new("dry")
        .failed("release.yml", vec![run.clone()])
        .jobs(10, &release_jobs())
        .current_pr("release.yml", &run)
        .sweep(true);
    assert!(out.ok, "{}", out.summary);
    assert_eq!(out.posts(), Vec::<&str>::new());
    assert!(out.summary.contains("would re-run"), "{}", out.summary);
    assert!(out.stdout.contains("would re-run"), "{}", out.stdout);
}

#[test]
fn one_failing_call_does_not_stop_the_other_runs() {
    let broken = run(10, "pull_request", "board/y");
    let healthy = run(11, "pull_request", "board/x");
    let out = Fake::new("error")
        .failed("release.yml", vec![broken, healthy.clone()])
        .error("actions/runs/10/jobs?")
        .jobs(11, &release_jobs())
        .current_pr("release.yml", &healthy)
        .sweep(false);
    assert!(!out.ok, "a failed call fails the sweep");
    assert_eq!(out.posts(), [rerun_failed(11)]);
    assert!(out.summary.contains("run 10"), "{}", out.summary);
}

/// The knock-on rule names a step of `ci.yml`'s `package` and of
/// `release.yml`'s `stage`.
#[test]
fn the_knock_on_step_name_is_the_one_both_aggregators_use() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
        "Scripts/retry-no-runner.sh",
    ] {
        let text = std::fs::read_to_string(root.join(file)).expect("the file reads");
        assert!(text.contains(VERIFY), "{file} names `{VERIFY}`");
    }
}
