//! The licence facts the relicense (ADR 0057) pins, read from the tree.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_licence_file_is_the_agpl() {
    let l = read("LICENSE");
    assert!(l.contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
    assert!(l.contains("Version 3"));
}

#[test]
fn the_workspace_is_agpl_and_both_crates_inherit_it() {
    assert!(read("rust/Cargo.toml").contains("license = \"AGPL-3.0-only\""));
    for c in ["rust/core/Cargo.toml", "rust/cli/Cargo.toml"] {
        assert!(read(c).contains("license.workspace = true"), "{c}");
    }
}

#[test]
fn examples_stay_mit() {
    assert!(read("examples/LICENSE").starts_with("MIT License"));
    for m in [
        "examples/.claude-plugin/plugin.json",
        ".claude-plugin/marketplace.json",
    ] {
        assert!(read(m).contains("\"license\": \"MIT\""), "{m}");
    }
}

#[test]
fn the_notice_keeps_the_mit_notice_and_lists_real_skills() {
    let n = read("NOTICE.txt");
    assert!(n.contains("MIT License"));
    assert!(n.contains("Copyright (c) 2026 Gianni Acquisto"));
    assert!(!n.contains("Swift"));
    let mut seen = 0;
    for line in n.lines() {
        if let Some(p) = line.trim().strip_prefix("* examples/skills/") {
            assert!(root().join("examples/skills").join(p).is_file(), "{p}");
            seen += 1;
        }
    }
    assert_eq!(seen, 12);
}

/// The reverse direction: a file that ships inside a vendored skill's folder
/// is listed, so a new one cannot go unattributed.
#[test]
fn every_file_of_a_vendored_skill_is_listed_in_the_notice() {
    let n = read("NOTICE.txt");
    let skills = root().join("examples/skills");
    let mut missing = Vec::new();
    let mut vendored = 0;
    for skill in std::fs::read_dir(&skills).expect("examples/skills lists") {
        let dir = skill.expect("entry").path();
        let Ok(head) = std::fs::read_to_string(dir.join("SKILL.md")) else {
            continue;
        };
        if !head.contains("mattpocock/skills") {
            continue;
        }
        vendored += 1;
        let mut pending = vec![dir];
        while let Some(d) = pending.pop() {
            for entry in std::fs::read_dir(&d).expect("skill folder lists") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let rel = path
                    .strip_prefix(&skills)
                    .expect("under examples/skills")
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                let line = format!("* examples/skills/{rel}");
                if !n.lines().any(|l| l.trim() == line) {
                    missing.push(line);
                }
            }
        }
    }
    assert!(vendored > 0, "no vendored skills found");
    assert!(
        missing.is_empty(),
        "not in NOTICE.txt:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_readme_licence_section_names_both_licences() {
    let r = read("README.md");
    let sec = r.split("## Licence").nth(1).expect("## Licence");
    assert!(sec.contains("AGPL-3.0-only"));
    assert!(sec.contains("examples/LICENSE"));
}
