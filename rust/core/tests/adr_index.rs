//! `docs/adr/README.md` indexes every record (DOC-4).
//!
//! Each `docs/adr/NNNN-*.md` needs a row in the index that links its file name,
//! and a `> **Status:**` line of its own, so the index and the record cannot
//! drift apart unseen. Two records share 0047, so the match is by file name,
//! not by number.
//!
//! The other direction holds too: a numbered record that a row links exists. A
//! fully replaced record is deleted and its row stays (ADR 0059), so a
//! `Deleted` row has to say what became of the record and which commit removed
//! it.
//!
//! Outside the index too, nothing points at a deleted record: a markdown link
//! to a numbered record, and a `docs/adr/` path to one, name a file that is
//! there. The scan reads the root markdown files, `docs/`, `examples/`,
//! `rust/`, `Scripts/` and `.github/`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn adr_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/adr")
        .canonicalize()
        .expect("docs/adr resolves")
}

#[test]
fn every_adr_has_an_index_row_and_a_status_line() {
    let dir = adr_dir();
    let index = fs::read_to_string(dir.join("README.md")).expect("the index reads");
    let mut problems = Vec::new();
    let mut seen = 0;
    for entry in fs::read_dir(&dir).expect("docs/adr lists") {
        let name = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if !is_record(&name) {
            continue;
        }
        seen += 1;
        if !index
            .lines()
            .any(|l| l.starts_with("| ") && l.contains(&format!("]({name})")))
        {
            problems.push(format!("{name}: no row in docs/adr/README.md"));
        }
        let text = fs::read_to_string(dir.join(&name)).expect("the record reads");
        if !text.lines().any(|l| l.starts_with("> **Status:**")) {
            problems.push(format!("{name}: no `> **Status:**` line"));
        }
    }
    assert!(seen > 0, "no records found");
    assert!(
        problems.is_empty(),
        "ADR index out of step:\n{}",
        problems.join("\n")
    );
}

/// What is wrong with the index rows: a link to a numbered record that `exists`
/// denies, or a `Deleted` row without `Replaced by` or `Retired by` and a
/// commit id in backticks.
fn row_problems(index: &str, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut problems = Vec::new();
    for row in index.lines().filter(|l| l.starts_with("| ")) {
        for target in row.split("](").skip(1) {
            let target = target.split([')', '#']).next().unwrap_or_default();
            if is_record(target) && !exists(target) {
                problems.push(format!("{target}: a row links it and it does not exist"));
            }
        }
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        if cells.get(3) != Some(&"Deleted") {
            continue;
        }
        let number = cells[1];
        if !row.contains("Replaced by ") && !row.contains("Retired by ") {
            problems.push(format!("{number}: no `Replaced by` or `Retired by`"));
        }
        if !row.split('`').skip(1).step_by(2).any(is_commit_id) {
            problems.push(format!("{number}: no commit id in backticks"));
        }
    }
    problems
}

/// A numbered record's file name, such as `0001-store-protocol.md`.
fn is_record(name: &str) -> bool {
    name.len() > 5
        && name.ends_with(".md")
        && !name.contains('/')
        && name.chars().take(4).all(|c| c.is_ascii_digit())
}

/// A full or abbreviated commit id.
fn is_commit_id(text: &str) -> bool {
    (7..=40).contains(&text.len()) && text.chars().all(|c| c.is_ascii_hexdigit())
}

#[test]
fn every_linked_record_exists_and_a_deleted_row_says_what_became_of_it() {
    let dir = adr_dir();
    let index = fs::read_to_string(dir.join("README.md")).expect("the index reads");
    let problems = row_problems(&index, |name| dir.join(name).is_file());
    assert!(
        problems.is_empty(),
        "ADR index out of step:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_row_check_passes_good_rows_and_names_bad_ones() {
    let exists = |name: &str| name == "0002-new.md";
    let count = |row: &str| row_problems(row, exists).len();

    // Good: a live record, a number that never landed, and both kinds of
    // deleted row.
    assert_eq!(count("| 0002 | [New](0002-new.md) | In force | |"), 0);
    assert_eq!(
        count("| 0028 | (none) | Never landed | A branch did not merge. |"),
        0
    );
    assert_eq!(
        count("| 0001 | Old | Deleted | Replaced by [0002](0002-new.md). Removed in `0a1b2c3`. |"),
        0
    );
    assert_eq!(
        count("| 0001 | Old | Deleted | Retired by [the doc](../x.md). Removed in `0a1b2c3d4e`. |"),
        0
    );
    // Prose outside the table is not a row.
    assert_eq!(count("- [0001](0001-old.md): prose."), 0);

    // Bad: a row that links a file that is not there, in either cell.
    assert_eq!(count("| 0001 | [Old](0001-old.md) | In force | |"), 1);
    assert_eq!(
        count("| 0002 | [New](0002-new.md) | In force | Amends [0001](0001-old.md#why). |"),
        1
    );
    // Bad: a deleted row without what became of it, or without the commit.
    assert_eq!(count("| 0001 | Old | Deleted | Removed in `0a1b2c3`. |"), 1);
    assert_eq!(
        count("| 0001 | Old | Deleted | Replaced by [0002](0002-new.md). |"),
        1
    );
    assert_eq!(
        count("| 0001 | Old | Deleted | Replaced by `tandem.db`, see `0031`. |"),
        1
    );
}

/// The records `text` points at that `exists` denies, each with its line
/// number: the target of a markdown link to a numbered record, and a
/// `docs/adr/` path to one.
fn dangling_records(text: &str, exists: impl Fn(&str) -> bool) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let links = line.split("](").skip(1).map(|rest| {
            let target = rest.split([')', '#', ' ']).next().unwrap_or_default();
            target.rsplit('/').next().unwrap_or_default()
        });
        let paths = line.split("docs/adr/").skip(1).map(|rest| {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c)))
                .unwrap_or(rest.len());
            rest[..end].trim_end_matches('.')
        });
        let gone: BTreeSet<&str> = links
            .chain(paths)
            .filter(|name| is_record(name) && !exists(name))
            .collect();
        found.extend(gone.into_iter().map(|name| (i + 1, name.to_string())));
    }
    found
}

/// Every file under `path`, leaving out build output and links.
fn files_under(path: &Path, out: &mut Vec<PathBuf>) {
    let kind = fs::symlink_metadata(path)
        .expect("the path stats")
        .file_type();
    if kind.is_file() {
        out.push(path.to_path_buf());
    } else if kind.is_dir() && path.file_name().is_some_and(|n| n != "target") {
        for entry in fs::read_dir(path).expect("the folder lists") {
            files_under(&entry.expect("entry").path(), out);
        }
    }
}

#[test]
fn nothing_in_the_tree_points_at_a_record_that_is_not_there() {
    let dir = adr_dir();
    let root = dir.join("../..").canonicalize().expect("the root resolves");
    let mut files = Vec::new();
    for entry in fs::read_dir(&root).expect("the root lists") {
        let path = entry.expect("entry").path();
        if path.is_file() && path.extension().is_some_and(|e| e == "md") {
            files.push(path);
        }
    }
    for folder in ["docs", "examples", "rust", "Scripts", ".github"] {
        files_under(&root.join(folder), &mut files);
    }
    files.sort();
    // This file's own sample rows name made-up records.
    files.retain(|f| !f.ends_with("rust/core/tests/adr_index.rs"));
    assert!(!files.is_empty(), "no files found");

    let mut problems = Vec::new();
    for file in files {
        let bytes = fs::read(&file).expect("the file reads");
        let text = String::from_utf8_lossy(&bytes);
        let shown = file.strip_prefix(&root).expect("under the root").display();
        for (line, name) in dangling_records(&text, |name| dir.join(name).is_file()) {
            problems.push(format!("{shown}:{line}: docs/adr/{name} does not exist"));
        }
    }
    assert!(
        problems.is_empty(),
        "links to records that are gone:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_link_check_passes_good_pointers_and_names_dangling_ones() {
    let exists = |name: &str| name == "0002-new.md";
    let found = |text: &str| dangling_records(text, exists);

    // Good: records that are there, the index, plain numbers, a record name
    // that is neither a link nor a `docs/adr/` path, and another kind of file.
    assert!(found("[ADR 0002](0002-new.md) and [why](adr/0002-new.md#why)").is_empty());
    assert!(found("see `docs/adr/0002-new.md`, or docs/adr/0002-new.md.").is_empty());
    assert!(found("[ADR 0001](README.md), ADR 0001, `0001-old.md`").is_empty());
    assert!(found("[notes](2026-old.txt) and docs/adr/README.md").is_empty());

    // Bad: a link, in any folder spelling and with a fragment or a title.
    for text in [
        "[ADR 0001](0001-old.md)",
        "[ADR 0001](../docs/adr/0001-old.md#why)",
        "[ADR 0001](adr/0001-old.md \"Old\")",
        "[ADR 0001](https://example.com/blob/main/docs/adr/0001-old.md)",
    ] {
        assert_eq!(found(text), [(1, "0001-old.md".to_string())], "{text}");
    }
    // Bad: a bare path, on the line it sits on, once per line.
    assert_eq!(
        found("fine\n//! see docs/adr/0001-old.md.\n"),
        [(2, "0001-old.md".to_string())]
    );
}
