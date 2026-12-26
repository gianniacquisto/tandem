//! TAN-982: the scripts behind the automatic patch release, run against scratch
//! git repositories. `next-patch.sh` counts the next tag from the highest
//! semver tag, `patch-tag.sh` names a merged backport's tag (TAN-1001),
//! `release-notes.sh` reads a patch tag's cherry-pick trailers, and
//! `lock-bumps.sh` names the crates a lock change bumped, `patch-check.sh`
//! refuses a merge that carries a major (TAN-988), and `pin-check.sh` says
//! whether the plugin pin moves to a release (TAN-983).

// The scripts run on the Linux runner; the Windows `test` leg has no POSIX `sh`
// with these paths, so the whole file is Unix-only.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../Scripts")
        .join(name)
        .canonicalize()
        .expect("the script exists")
}

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "tandem-patch-release-{label}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn repo(label: &str) -> PathBuf {
    let dir = scratch(label);
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "start"]);
    dir
}

struct Run {
    ok: bool,
    code: i32,
    stdout: String,
    stderr: String,
}

fn sh(dir: &Path, name: &str, args: &[&str]) -> Run {
    let out = Command::new("sh")
        .current_dir(dir)
        .arg(script(name))
        .args(args)
        // No `gh` in a scratch repo: the notes fall back to the branch name.
        .env("RELEASE_NOTES_GH", "no-such-gh")
        .output()
        .expect("the script runs");
    Run {
        ok: out.status.success(),
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

/// A PR merge on `main`: a branch with one file, merged with a merge commit
/// whose subject is GitHub's, so the notes read the PR number from it.
fn merge_pr(dir: &Path, number: u32, branch: &str, file: &str) -> String {
    git(dir, &["switch", "-q", "-c", branch, "main"]);
    std::fs::write(dir.join(file), file).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", &format!("work for #{number}")]);
    git(dir, &["switch", "-q", "main"]);
    git(
        dir,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            &format!("Merge pull request #{number} from o/{branch}"),
            branch,
        ],
    );
    git(dir, &["rev-parse", "HEAD"])
}

#[test]
fn next_patch_bumps_the_highest_semver_tag() {
    let dir = repo("semver");
    for tag in [
        "v2.9.1",
        "v3.0.0",
        "v3.2.0",
        "v3.10.0",
        "v3.10.0-rc1",
        "nightly",
    ] {
        git(&dir, &["tag", tag]);
    }
    let run = sh(&dir, "next-patch.sh", &[]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout.trim(), "v3.10.0 v3.10.1");
}

#[test]
fn next_patch_refuses_an_existing_tag() {
    let dir = repo("exists");
    git(&dir, &["tag", "v1.0.0"]);
    // Another run pushed v1.0.1 to origin after this checkout fetched its tags.
    let origin = scratch("exists-origin");
    git(&origin, &["init", "-q", "--bare", "-b", "main"]);
    git(&dir, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&dir, &["push", "-q", "origin", "main", "v1.0.0"]);
    git(&dir, &["tag", "v1.0.1"]);
    git(&dir, &["push", "-q", "origin", "v1.0.1"]);
    git(&dir, &["tag", "-d", "v1.0.1"]);
    let run = sh(&dir, "next-patch.sh", &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stderr.contains("v1.0.1 already exists"),
        "{}",
        run.stderr
    );
}

#[test]
fn next_patch_refuses_a_change_already_in_a_tag() {
    let dir = repo("rerun");
    git(&dir, &["tag", "v1.0.0"]);
    let merge = merge_pr(&dir, 2, "dependabot/cargo/dep", "dep.txt");
    let fresh = sh(&dir, "next-patch.sh", &[&merge]);
    assert!(fresh.ok, "{}", fresh.stderr);
    assert_eq!(fresh.stdout.trim(), "v1.0.0 v1.0.1");

    git(&dir, &["switch", "-q", "-c", "release/v1.0.1", "v1.0.0"]);
    git(&dir, &["cherry-pick", "-x", "-m", "1", &merge]);
    git(&dir, &["tag", "v1.0.1"]);
    git(&dir, &["switch", "-q", "main"]);

    let again = sh(&dir, "next-patch.sh", &[&merge]);
    assert_eq!(again.code, 3, "{}", again.stderr);
    assert!(
        again.stderr.contains("already in a tag"),
        "{}",
        again.stderr
    );
}

/// A merge that a release already holds, not as a cherry-pick: `v3.4.0` was
/// tagged on `main` after its Dependabot merge.
#[test]
fn next_patch_refuses_a_merge_the_latest_tag_holds() {
    let dir = repo("held");
    git(&dir, &["tag", "v1.0.0"]);
    let merge = merge_pr(&dir, 2, "dependabot/cargo/dep", "dep.txt");
    git(&dir, &["tag", "v1.1.0"]);
    let run = sh(&dir, "next-patch.sh", &[&merge]);
    assert_eq!(run.code, 3, "{}", run.stderr);
}

/// What `patch-backport.yml` and the PR's merge leave: `main`'s merge `picked`
/// cherry-picked onto a backport branch and merged into `release/1.0`. Answers
/// the merge, and records the branch as origin's, as a fetch would.
fn backport(dir: &Path, number: u32, original: u32, picked: &str) -> String {
    let branch = format!("backport/1.0/pr-{original}");
    if git(dir, &["branch", "--list", "release/1.0"]).is_empty() {
        git(dir, &["branch", "release/1.0", "v1.0.0"]);
    }
    git(dir, &["switch", "-q", "-c", &branch, "release/1.0"]);
    git(dir, &["cherry-pick", "-x", "-m", "1", picked]);
    git(dir, &["switch", "-q", "release/1.0"]);
    let subject = format!("Merge pull request #{number} from o/{branch}");
    git(dir, &["merge", "-q", "--no-ff", "-m", &subject, &branch]);
    let merge = git(dir, &["rev-parse", "HEAD"]);
    git(
        dir,
        &["update-ref", "refs/remotes/origin/release/1.0", &merge],
    );
    git(dir, &["switch", "-q", "main"]);
    merge
}

/// The history the notes tests read: v1.0.0, then feature PR A (#1) and
/// Dependabot PR D (#2) on `main`; v1.0.1 is D backported through PR #3.
fn patched_history(label: &str) -> PathBuf {
    let dir = repo(label);
    git(&dir, &["tag", "v1.0.0"]);
    merge_pr(&dir, 1, "board/feature-a", "a.txt");
    let d = merge_pr(&dir, 2, "dependabot/cargo/dep", "dep.txt");
    let merge = backport(&dir, 3, 2, &d);
    git(&dir, &["tag", "v1.0.1", &merge]);
    dir
}

#[test]
fn patch_tag_counts_on_the_line_and_carries_no_unreleased_work() {
    let dir = patched_history("tag-next");
    let e = merge_pr(&dir, 4, "dependabot/cargo/other", "other.txt");
    let merge = backport(&dir, 5, 4, &e);
    let run = sh(&dir, "patch-tag.sh", &[&merge, "release/1.0"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout.trim(), "v1.0.2");
    let tree = git(&dir, &["ls-tree", "--name-only", &merge]);
    assert_eq!(tree, "dep.txt\nother.txt", "a.txt has not shipped");
}

#[test]
fn patch_tag_skips_a_merge_already_in_a_tag() {
    let dir = patched_history("tag-again");
    let run = sh(&dir, "patch-tag.sh", &["v1.0.1", "release/1.0"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert!(run.stderr.contains("already in a tag"), "{}", run.stderr);
}

/// A backport that merges after the next minor shipped must not become that
/// minor's patch: its tree is the older line's.
#[test]
fn patch_tag_skips_a_line_that_is_no_longer_the_latest() {
    let dir = patched_history("tag-old-line");
    let e = merge_pr(&dir, 4, "dependabot/cargo/other", "other.txt");
    let merge = backport(&dir, 5, 4, &e);
    git(&dir, &["tag", "v1.1.0", "main"]);
    let run = sh(&dir, "patch-tag.sh", &[&merge, "release/1.0"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert!(run.stderr.contains("no more patches"), "{}", run.stderr);
    assert_eq!(run.stdout, "");
}

#[test]
fn patch_tag_refuses_a_commit_that_is_not_on_the_line() {
    let dir = patched_history("tag-off-line");
    merge_pr(&dir, 4, "board/feature-b", "b.txt");
    let run = sh(&dir, "patch-tag.sh", &["main", "release/1.0"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let run = sh(&dir, "patch-tag.sh", &["main", "main"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
}

fn bullets(notes: &str) -> Vec<String> {
    notes
        .lines()
        .filter(|line| line.starts_with("- #"))
        .map(|line| line.split_whitespace().nth(1).unwrap().to_string())
        .collect()
}

#[test]
fn release_notes_for_a_patch_list_only_its_dependabot_pr() {
    let dir = patched_history("notes-patch");
    let run = sh(&dir, "release-notes.sh", &["v1.0.1"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(bullets(&run.stdout), ["#2"], "{}", run.stdout);
}

/// The second patch of a line starts at the first, not at the minor.
#[test]
fn release_notes_for_a_second_patch_list_only_what_it_adds() {
    let dir = patched_history("notes-second-patch");
    let e = merge_pr(&dir, 4, "dependabot/cargo/other", "other.txt");
    let merge = backport(&dir, 5, 4, &e);
    git(&dir, &["tag", "v1.0.2", &merge]);
    let run = sh(&dir, "release-notes.sh", &["v1.0.2"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(bullets(&run.stdout), ["#4"], "{}", run.stdout);
}

#[test]
fn release_notes_for_the_next_minor_list_main_since_the_last_minor() {
    let dir = patched_history("notes-minor");
    merge_pr(&dir, 4, "board/feature-b", "b.txt");
    git(&dir, &["tag", "v1.1.0"]);
    let run = sh(&dir, "release-notes.sh", &["v1.1.0"]);
    assert!(run.ok, "{}", run.stderr);
    let mut listed = bullets(&run.stdout);
    listed.sort();
    assert_eq!(
        listed,
        ["#1", "#4"],
        "A and B, neither the patched D nor its backport PR:\n{}",
        run.stdout
    );
}

#[test]
fn lock_bumps_names_each_crate_whose_version_moved() {
    let dir = scratch("lock");
    let lock = |body: &str| {
        let mut text = String::from("version = 4\n\n");
        text.push_str(body);
        text
    };
    let old = lock(
        "[[package]]\nname = \"sha2\"\nversion = \"0.11.1\"\nchecksum = \"x\"\n\n\
         [[package]]\nname = \"serde\"\nversion = \"1.0.1\"\n\n\
         [[package]]\nname = \"syn\"\nversion = \"1.0.0\"\n\n\
         [[package]]\nname = \"syn\"\nversion = \"2.0.0\"\n",
    );
    let new = lock(
        "[[package]]\nname = \"sha2\"\nversion = \"0.11.3\"\nchecksum = \"y\"\n\n\
         [[package]]\nname = \"serde\"\nversion = \"1.0.1\"\n\n\
         [[package]]\nname = \"syn\"\nversion = \"1.0.0\"\n\n\
         [[package]]\nname = \"syn\"\nversion = \"2.0.1\"\n\n\
         [[package]]\nname = \"fresh\"\nversion = \"0.1.0\"\n",
    );
    std::fs::write(dir.join("old.lock"), old).unwrap();
    std::fs::write(dir.join("new.lock"), new).unwrap();
    let run = sh(&dir, "lock-bumps.sh", &["old.lock", "new.lock"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout.trim(), "sha2 0.11.1 0.11.3");
}

/// A commit as GitHub records one of Dependabot's: its author, and GitHub's
/// own address as the committer.
fn commit_as_dependabot(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "-c",
            "committer.email=noreply@github.com",
            "commit",
            "-q",
            "--author=dependabot[bot] <support@github.com>",
            "-m",
            message,
        ],
    );
}

/// A Dependabot PR merged on `main`, its commit message ending in the metadata
/// block Dependabot writes, one entry per `update-type` given.
fn merge_dependabot(dir: &Path, update_types: &[&str]) -> String {
    let mut message = String::from("Bump the cargo group\n\n---\nupdated-dependencies:\n");
    for (i, kind) in update_types.iter().enumerate() {
        message.push_str(&format!("- dependency-name: dep{i}\n"));
        if !kind.is_empty() {
            message.push_str(&format!("  update-type: {kind}\n"));
        }
    }
    message.push_str("...\n");
    dependabot_branch(dir, &message);
    merge_branch(dir)
}

fn dependabot_branch(dir: &Path, message: &str) {
    git(dir, &["switch", "-q", "-c", "dependabot/cargo/dep", "main"]);
    std::fs::write(dir.join("Cargo.lock"), "dep").unwrap();
    commit_as_dependabot(dir, message);
}

/// Merges the Dependabot branch into `main`, as the PR's merge button does.
fn merge_branch(dir: &Path) -> String {
    git(dir, &["switch", "-q", "main"]);
    git(
        dir,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Merge pull request #2",
            "dependabot/cargo/dep",
        ],
    );
    git(dir, &["rev-parse", "HEAD"])
}

fn patch_check(label: &str, update_types: &[&str]) -> Run {
    let dir = repo(label);
    let merge = merge_dependabot(&dir, update_types);
    sh(&dir, "patch-check.sh", &[&merge])
}

#[test]
fn patch_check_says_nothing_for_patch_and_minor_updates() {
    let run = patch_check(
        "check-ok",
        &["version-update:semver-patch", "version-update:semver-minor"],
    );
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout, "");
}

#[test]
fn patch_check_refuses_a_group_that_carries_a_major() {
    let run = patch_check(
        "check-major",
        &["version-update:semver-patch", "version-update:semver-major"],
    );
    assert!(run.ok, "{}", run.stderr);
    assert!(run.stdout.contains("semver-major"), "{:?}", run.stdout);
}

/// Fail closed, as the auto-merge gate does: no update type is not "patch".
#[test]
fn patch_check_refuses_an_update_with_no_known_type() {
    for (label, types) in [
        ("check-none", &[][..]),
        ("check-blank", &["version-update:semver-patch", ""][..]),
        ("check-odd", &["something-new"][..]),
    ] {
        let run = patch_check(label, types);
        assert!(run.ok, "{}", run.stderr);
        assert!(!run.stdout.is_empty(), "{label} passed");
    }
}

/// A person who squashes or rebases the PR leaves one commit and no `^2`.
#[test]
fn patch_check_reads_a_merge_that_is_a_single_commit() {
    let dir = repo("check-squash");
    std::fs::write(dir.join("Cargo.lock"), "dep").unwrap();
    commit_as_dependabot(
        &dir,
        "Bump dep\n\n- dependency-name: dep\n  update-type: version-update:semver-major",
    );
    let run = sh(&dir, "patch-check.sh", &["HEAD"]);
    assert!(run.ok, "{}", run.stderr);
    assert!(run.stdout.contains("semver-major"), "{:?}", run.stdout);
}

/// A person can push to a Dependabot branch; a patch carries only dependencies.
#[test]
fn patch_check_refuses_a_change_outside_the_cargo_files() {
    let dir = repo("check-extra");
    std::fs::write(dir.join("src.rs"), "x").unwrap();
    std::fs::write(dir.join("Cargo.lock"), "x").unwrap();
    let message = "Bump\n\n- dependency-name: dep\n  update-type: version-update:semver-patch";
    commit_as_dependabot(&dir, message);
    let run = sh(&dir, "patch-check.sh", &["HEAD"]);
    assert!(run.ok, "{}", run.stderr);
    assert!(run.stdout.contains("src.rs"), "{:?}", run.stdout);
}

const PATCH_BUMP: &str = "Bump dep\n\n---\nupdated-dependencies:\n\
- dependency-name: dep\n  update-type: version-update:semver-patch\n...\n";

/// Commits everything as a person, under a name of their own.
fn commit_as_person(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    let author = "--author=Jane Doe <jane@example.com>";
    git(dir, &["commit", "-q", author, "-m", message]);
}

fn check_refuses(dir: &Path, sha: &str, names: &[&str]) {
    let run = sh(dir, "patch-check.sh", &[sha]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout.lines().count(), 1, "{:?}", run.stdout);
    for name in names {
        assert!(run.stdout.contains(name), "{name}: {:?}", run.stdout);
    }
}

#[test]
fn patch_check_refuses_a_persons_commit_to_the_lock() {
    let dir = repo("check-person");
    dependabot_branch(&dir, PATCH_BUMP);
    std::fs::write(dir.join("Cargo.lock"), "dep and more").unwrap();
    commit_as_person(&dir, "add a crate");
    let added = git(&dir, &["rev-parse", "--short", "HEAD"]);
    let merge = merge_branch(&dir);
    check_refuses(&dir, &merge, &["Jane Doe", &added]);
}

/// `git commit --amend` keeps the author and changes the committer.
#[test]
fn patch_check_refuses_a_dependabot_commit_a_person_amended() {
    let dir = repo("check-amend");
    dependabot_branch(&dir, PATCH_BUMP);
    std::fs::write(dir.join("Cargo.lock"), "amended").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "--amend", "--no-edit"]);
    let merge = merge_branch(&dir);
    check_refuses(&dir, &merge, &["dependabot[bot]", "committed by t"]);
}

/// "Update branch" adds a merge of `main` that carries nothing of its own.
#[test]
fn patch_check_passes_a_clean_merge_of_main_into_the_branch() {
    let dir = repo("check-update");
    dependabot_branch(&dir, PATCH_BUMP);
    git(&dir, &["switch", "-q", "main"]);
    std::fs::write(dir.join("other.rs"), "x").unwrap();
    commit_as_person(&dir, "other work");
    git(&dir, &["switch", "-q", "dependabot/cargo/dep"]);
    git(
        &dir,
        &["merge", "-q", "--no-ff", "-m", "Merge main", "main"],
    );
    let merge = merge_branch(&dir);
    let run = sh(&dir, "patch-check.sh", &[&merge]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout, "");
}

#[test]
fn patch_check_refuses_a_merge_of_main_a_person_resolved() {
    let dir = repo("check-resolved");
    dependabot_branch(&dir, PATCH_BUMP);
    git(&dir, &["switch", "-q", "main"]);
    std::fs::write(dir.join("Cargo.lock"), "main").unwrap();
    commit_as_person(&dir, "lock on main");
    git(&dir, &["switch", "-q", "dependabot/cargo/dep"]);
    // The merge stops on the conflict, so `git` above would refuse its status.
    let status = Command::new("git")
        .current_dir(&dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["merge", "-q", "--no-ff", "main"])
        .output()
        .expect("git runs")
        .status;
    assert!(!status.success(), "the lock conflicts");
    std::fs::write(dir.join("Cargo.lock"), "resolved").unwrap();
    commit_as_person(&dir, "Merge main");
    let resolved = git(&dir, &["rev-parse", "--short", "HEAD"]);
    let merge = merge_branch(&dir);
    check_refuses(
        &dir,
        &merge,
        &[
            "resolves a conflict or adds a change",
            "Jane Doe",
            &resolved,
        ],
    );
}

/// A squash folds a person's commit into one that Dependabot still authors.
#[test]
fn patch_check_refuses_a_persons_co_author_trailer() {
    let dir = repo("check-coauthor");
    std::fs::write(dir.join("Cargo.lock"), "dep").unwrap();
    commit_as_dependabot(&dir, PATCH_BUMP);
    let alone = sh(&dir, "patch-check.sh", &["HEAD"]);
    assert!(alone.ok, "{}", alone.stderr);
    assert_eq!(alone.stdout, "");

    std::fs::write(dir.join("Cargo.lock"), "dep and more").unwrap();
    let message = format!(
        "{PATCH_BUMP}\nco-authored-by: dependabot[bot] <support@github.com>\n\
Co-Authored-By: Jane %s\\n Doe <jane@example.com>\n"
    );
    commit_as_dependabot(&dir, &message);
    check_refuses(&dir, "HEAD", &["co-authored by Jane %s\\n Doe."]);
}

/// A git command that fails must not read as "nothing found".
#[test]
fn patch_check_fails_on_a_commit_git_cannot_read() {
    let dir = repo("check-bad-sha");
    let run = sh(&dir, "patch-check.sh", &["no-such-commit"]);
    assert!(!run.ok, "{:?}", run.stdout);
}

/// A crate in `rust/` with no registry dependency, so cargo needs no network.
/// `lock` is the version its lock records.
fn write_crate(dir: &Path, version: &str, lock: &str) {
    std::fs::create_dir_all(dir.join("rust/src")).unwrap();
    std::fs::write(dir.join("rust/src/lib.rs"), "").unwrap();
    std::fs::write(
        dir.join("rust/Cargo.toml"),
        format!("[package]\nname = \"a\"\nversion = \"{version}\"\nedition = \"2021\"\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("rust/Cargo.lock"),
        format!("version = 4\n\n[[package]]\nname = \"a\"\nversion = \"{lock}\"\n"),
    )
    .unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", &format!("crate {version}")]);
}

fn apply(dir: &Path, sha: &str, branch: &str) -> Run {
    // From outside the checkout, as the workflow runs it. Git reads the
    // committer from the repository's config here.
    git(dir, &["config", "user.name", "t"]);
    git(dir, &["config", "user.email", "t@example.com"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    let run = sh(dir, "patch-apply.sh", &[sha, "v1.0.0", branch]);
    assert!(git(dir, &["status", "--porcelain"]).is_empty());
    run
}

#[test]
fn patch_apply_picks_only_the_merge_and_a_second_run_makes_the_same_commit() {
    let dir = repo("apply-pick");
    write_crate(&dir, "0.1.0", "0.1.0");
    git(&dir, &["tag", "v1.0.0"]);
    std::fs::write(dir.join("unreleased.txt"), "x").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "feature"]);
    write_crate(&dir, "0.2.0", "0.2.0");
    // `cherry-pick -m 1` needs a merge, which is what a PR leaves.
    let tip = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD^"]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "Merge #2", &tip]);
    let sha = git(&dir, &["rev-parse", "HEAD"]);

    let run = apply(&dir, &sha, "one");
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.stdout.trim(), "the cherry-pick applied");
    assert!(!dir.join("unreleased.txt").exists(), "unreleased work");
    let body = git(&dir, &["log", "-1", "--format=%B"]);
    assert!(body.contains(&format!("(cherry picked from commit {sha})")));

    let again = apply(&dir, &sha, "two");
    assert!(again.ok, "{}", again.stderr);
    assert_eq!(
        git(&dir, &["rev-parse", "one"]),
        git(&dir, &["rev-parse", "two"]),
        "a re-run pushes the same commit"
    );
}

/// The pick is clean for git, but the lock it leaves does not fit.
#[test]
fn patch_apply_rebuilds_a_lock_that_picks_cleanly_but_does_not_fit() {
    let dir = repo("apply-stale");
    write_crate(&dir, "0.1.0", "0.1.0");
    git(&dir, &["tag", "v1.0.0"]);
    write_crate(&dir, "0.2.0", "0.1.0");
    let tip = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD^"]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "Merge #2", &tip]);
    let sha = git(&dir, &["rev-parse", "HEAD"]);

    let run = apply(&dir, &sha, "one");
    assert!(run.ok, "{}", run.stderr);
    assert!(run.stdout.contains("does not fit"), "{}", run.stdout);
    let lock = std::fs::read_to_string(dir.join("rust/Cargo.lock")).unwrap();
    assert!(lock.contains("version = \"0.2.0\""), "{lock}");
    let body = git(&dir, &["log", "-1", "--format=%B"]);
    assert!(body.contains(&format!("(cherry picked from commit {sha})")));
}

#[test]
fn patch_apply_fails_and_leaves_the_line_as_it_was() {
    let dir = repo("apply-fail");
    write_crate(&dir, "0.1.0", "0.1.0");
    git(&dir, &["tag", "v1.0.0"]);
    write_crate(&dir, "0.2.0", "0.2.0");
    write_crate(&dir, "0.3.0", "0.3.0");
    let tip = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD^"]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "Merge #3", &tip]);
    let sha = git(&dir, &["rev-parse", "HEAD"]);

    let run = apply(&dir, &sha, "one");
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert_eq!(
        git(&dir, &["rev-parse", "one"]),
        git(&dir, &["rev-parse", "v1.0.0"])
    );
}

/// `lock-bumps.sh` leaves out a crate with several versions, so the rebuild can
/// miss one. The notes would list the PR as shipped, so it must fail instead.
#[test]
fn patch_apply_refuses_a_rebuild_that_drops_a_version_the_merge_brought() {
    let dir = repo("apply-drop");
    write_crate(&dir, "0.1.0", "0.1.0");
    git(&dir, &["tag", "v1.0.0"]);
    let second = "0.2.0\"\n\n[[package]]\nname = \"a\"\nversion = \"0.9.0";
    write_crate(&dir, "0.2.0", second);
    let tip = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD^"]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "Merge #2", &tip]);
    let sha = git(&dir, &["rev-parse", "HEAD"]);

    let run = apply(&dir, &sha, "one");
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(run.stderr.contains("lacks a 0.9.0"), "{}", run.stderr);
}

/// A patch tagged on `main` by hand is not on the line.
#[test]
fn patch_tag_refuses_a_line_that_lacks_the_latest_tag() {
    let dir = patched_history("tag-hand-cut");
    git(&dir, &["tag", "v1.0.2", "main"]);
    let e = merge_pr(&dir, 4, "dependabot/cargo/other", "other.txt");
    let merge = backport(&dir, 5, 4, &e);
    let run = sh(&dir, "patch-tag.sh", &[&merge, "release/1.0"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stderr.contains("does not hold"), "{}", run.stderr);
}

/// A scratch repo whose marketplace manifest pins `reference` (TAN-983).
fn pinned(label: &str, reference: &str) -> PathBuf {
    let dir = repo(label);
    std::fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
    std::fs::write(
        dir.join(".claude-plugin/marketplace.json"),
        format!("{{\n  \"source\": {{\n    \"ref\": \"{reference}\"\n  }}\n}}\n"),
    )
    .unwrap();
    dir
}

#[test]
fn pin_check_never_moves_the_pin_backwards() {
    // A patch v3.2.1 released after a manual v3.3.0: the highest tag wins.
    for (label, pin, released) in [
        ("older-patch", "v3.3.0", "3.2.1"),
        ("older-minor", "v3.10.0", "3.9.0"),
    ] {
        let dir = pinned(label, pin);
        let run = sh(&dir, "pin-check.sh", &[released]);
        assert!(run.ok, "{}", run.stderr);
        assert!(
            run.stdout.contains("lower than") && run.stdout.contains(pin),
            "{released} after {pin}: {:?}",
            run.stdout
        );
    }
}

#[test]
fn pin_check_skips_a_pin_that_already_names_the_tag() {
    let dir = pinned("same", "v3.3.0");
    let run = sh(&dir, "pin-check.sh", &["3.3.0"]);
    assert!(run.ok, "{}", run.stderr);
    assert!(run.stdout.contains("already names"), "{:?}", run.stdout);
}

#[test]
fn pin_check_says_nothing_when_the_pin_should_move() {
    for (label, pin, released) in [
        ("newer-patch", "v3.3.0", "3.3.1"),
        ("newer-by-number", "v3.9.0", "3.10.0"),
        ("unpinned", "main", "3.0.0"),
    ] {
        let dir = pinned(label, pin);
        let run = sh(&dir, "pin-check.sh", &[released]);
        assert!(run.ok, "{}", run.stderr);
        assert_eq!(run.stdout, "", "{released} after {pin}");
    }
}

/// An unreadable manifest fails the run: empty output would read as "pin it".
#[test]
fn pin_check_fails_when_the_manifest_has_no_ref() {
    let dir = pinned("no-ref", "v1.0.0");
    std::fs::write(dir.join(".claude-plugin/marketplace.json"), "{}\n").unwrap();
    let run = sh(&dir, "pin-check.sh", &["1.0.1"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
}
