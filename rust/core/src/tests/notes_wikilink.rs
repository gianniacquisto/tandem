//! Ported from `NotesWikilinkTests`: the grammar (bare, qualified, alias,
//! fragment, the first-`#`-then-first-`|` split, the same-note form), the
//! case-insensitive exactly-one resolution, and the scanner's exemptions.

use crate::notes::wikilink::{BoardNames, BoardProject, LinkResolution, Wikilink};

use super::notes_support::Vault;

// MARK: - Grammar

#[test]
fn parse_bare_target_and_display() {
    let link = Wikilink::parse("Note").expect("a bare link");
    assert_eq!(link.target, "Note");
    assert_eq!(link.fragment, None);
    assert_eq!(link.alias, None);
    assert_eq!(link.display_text(), "Note");
}

#[test]
fn parse_alias_displays_the_alias() {
    let link = Wikilink::parse("Note|Alias").expect("an aliased link");
    assert_eq!(link.target, "Note");
    assert_eq!(link.alias.as_deref(), Some("Alias"));
    assert_eq!(link.display_text(), "Alias");
}

#[test]
fn parse_fragment_displays_the_fragment() {
    let link = Wikilink::parse("Note#Heading").expect("a fragment link");
    assert_eq!(link.target, "Note");
    assert_eq!(link.fragment.as_deref(), Some("Heading"));
    assert_eq!(link.alias, None);
    assert_eq!(link.display_text(), "Heading");
}

#[test]
fn parse_fragment_and_alias_split_at_the_first_hash_then_pipe() {
    let link = Wikilink::parse("Note#Heading|Alias").expect("a full link");
    assert_eq!(link.target, "Note");
    assert_eq!(link.fragment.as_deref(), Some("Heading"));
    assert_eq!(link.alias.as_deref(), Some("Alias"));
    assert_eq!(link.display_text(), "Alias");
}

#[test]
fn parse_later_hash_and_pipe_stay_in_the_fragment_or_alias() {
    let link = Wikilink::parse("a#b|c#d").expect("a link");
    assert_eq!(link.target, "a");
    assert_eq!(link.fragment.as_deref(), Some("b"));
    assert_eq!(link.alias.as_deref(), Some("c#d"));
    assert_eq!(link.display_text(), "c#d");
}

#[test]
fn parse_alias_before_fragment_is_still_parsed() {
    let link = Wikilink::parse("a|b#Heading").expect("a reversed link");
    assert_eq!(link.target, "a");
    assert_eq!(link.alias.as_deref(), Some("b"));
    assert_eq!(link.fragment.as_deref(), Some("Heading"));
    assert_eq!(link.display_text(), "b");
}

#[test]
fn parse_an_empty_or_whitespace_only_target_is_not_a_link() {
    assert!(Wikilink::parse("").is_none());
    assert!(Wikilink::parse("   ").is_none());
    assert!(Wikilink::parse("\t").is_none());
}

#[test]
fn parse_the_same_note_form_is_not_a_link() {
    assert!(Wikilink::parse("#Heading").is_none());
    assert!(Wikilink::parse("#").is_none());
}

#[test]
fn parse_empty_edge_cases() {
    assert!(Wikilink::parse("|alias").is_none());
    let link = Wikilink::parse("a|").expect("a link");
    assert_eq!(link.target, "a");
    assert_eq!(link.alias, None);
    assert_eq!(link.display_text(), "a");
}

// MARK: - Resolution

#[test]
fn resolve_bare_matches_the_basename_case_insensitively() {
    let vault = Vault::new("wikilink-bare");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    assert_eq!(
        notes.resolve("note"),
        LinkResolution::Resolved("Note.md".to_string())
    );
    assert_eq!(
        notes.resolve("NOTE"),
        LinkResolution::Resolved("Note.md".to_string())
    );
    assert_eq!(
        notes.resolve("note.md"),
        LinkResolution::Resolved("Note.md".to_string())
    );
}

#[test]
fn resolve_zero_matches_is_broken() {
    let vault = Vault::new("wikilink-zero");
    vault.stage("a.md", "x");
    let notes = vault.notes();

    assert_eq!(notes.resolve("missing"), LinkResolution::Broken);
    assert_eq!(notes.resolve("a/x"), LinkResolution::Broken);
}

#[test]
fn resolve_a_unique_bare_target_in_a_subfolder() {
    let vault = Vault::new("wikilink-subfolder");
    vault.stage("a/x.md", "x");
    assert_eq!(
        vault.notes().resolve("x"),
        LinkResolution::Resolved("a/x.md".to_string())
    );
}

#[test]
fn resolve_duplicate_basenames_are_broken_never_a_silent_match() {
    let vault = Vault::new("wikilink-duplicates");
    vault.stage("a/x.md", "1");
    vault.stage("b/x.md", "2");
    vault.stage("x.md", "3");
    let notes = vault.notes();

    assert_eq!(notes.resolve("x"), LinkResolution::Broken);
    assert_eq!(notes.resolve("X"), LinkResolution::Broken);
    assert_eq!(
        notes.resolve("b/x"),
        LinkResolution::Resolved("b/x.md".to_string())
    );
}

#[test]
fn resolve_qualified_targets_are_paths_case_insensitively() {
    let vault = Vault::new("wikilink-qualified");
    vault.stage("projects/plan.md", "p");
    let notes = vault.notes();

    assert_eq!(
        notes.resolve("projects/plan"),
        LinkResolution::Resolved("projects/plan.md".to_string())
    );
    assert_eq!(
        notes.resolve("Projects/PLAN"),
        LinkResolution::Resolved("projects/plan.md".to_string())
    );
    assert_eq!(
        notes.resolve("projects/plan.md"),
        LinkResolution::Resolved("projects/plan.md".to_string())
    );
    assert_eq!(notes.resolve("other/plan"), LinkResolution::Broken);
    assert_eq!(notes.resolve("projects/deep/plan"), LinkResolution::Broken);
}

#[test]
fn resolve_attachments_are_never_linkable() {
    let vault = Vault::new("wikilink-attachments");
    vault.stage("photo.png", "img");
    vault.stage("a/photo.png", "img2");
    let notes = vault.notes();

    assert_eq!(notes.resolve("photo"), LinkResolution::Broken);
    assert_eq!(notes.resolve("photo.png"), LinkResolution::Broken);
    assert_eq!(notes.resolve("a/photo"), LinkResolution::Broken);
}

// MARK: - Scanning

#[test]
fn scan_a_wikilink_outside_code_carries_range_form_and_resolution() {
    let vault = Vault::new("wikilink-scan");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    let text = "see [[Note]] here";
    let found = notes.links(text);
    assert_eq!(found.len(), 1);
    let occurrence = &found[0];
    assert_eq!(&text[occurrence.start..occurrence.end], "[[Note]]");
    assert_eq!(occurrence.link.target, "Note");
    assert_eq!(
        occurrence.resolution,
        LinkResolution::Resolved("Note.md".to_string())
    );
    assert_eq!(occurrence.line, text);
}

#[test]
fn scan_broken_links_are_reported() {
    let vault = Vault::new("wikilink-broken");
    let found = vault.notes().links("[[Missing]]");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].resolution, LinkResolution::Broken);
}

#[test]
fn scan_fenced_code_blocks_are_literal_text() {
    let vault = Vault::new("wikilink-fenced");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    let backticks = "before\n```\n[[Note]]\n```\nafter [[Note]]";
    let tildes = "~~~swift\n[[Note]]\n~~~";
    assert_eq!(notes.links(backticks).len(), 1, "only the real link");
    assert!(notes.links(tildes).is_empty());
}

#[test]
fn scan_inline_code_is_literal_text() {
    let vault = Vault::new("wikilink-inline");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    let text = "use `[[Note]]` not [[Note]]";
    let found = notes.links(text);
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].start..found[0].end], "[[Note]]");
}

#[test]
fn scan_embeds_are_literal_text() {
    let vault = Vault::new("wikilink-embeds");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    assert!(notes.links("![[Note]]").is_empty());
    assert_eq!(notes.links("x ![[Note]] and [[Note]]").len(), 1);
}

#[test]
fn scan_an_unclosed_open_is_literal_text() {
    let vault = Vault::new("wikilink-unclosed");
    vault.stage("Note.md", "x");
    let notes = vault.notes();

    assert_eq!(notes.links("a [[Note\nb [[Note]]").len(), 1);
    assert!(notes.links("x [[Note").is_empty());
    assert!(notes.links("[[A\nB]]").is_empty());
}

#[test]
fn scan_the_first_close_wins() {
    let vault = Vault::new("wikilink-first-close");
    vault.stage("a.md", "x");
    let found = vault.notes().links("[[a]]b]] [[a]]");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].link.target, "a");
}

#[test]
fn scan_links_in_blockquotes_and_list_items_are_links() {
    let vault = Vault::new("wikilink-blocks");
    vault.stage("Note.md", "x");
    let found = vault.notes().links("> quote [[Note]]\n- item [[Note]]");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].line, "> quote [[Note]]");
    assert_eq!(found[1].line, "- item [[Note]]");
}

#[test]
fn scan_indented_code_blocks_are_literal_text() {
    let vault = Vault::new("wikilink-indented");
    vault.stage("Note.md", "x");
    assert_eq!(vault.notes().links("    [[Note]]\nreal [[Note]]").len(), 1);
}

// MARK: - Typed links (ADR 0054)

fn names() -> BoardNames {
    BoardNames {
        projects: vec![BoardProject {
            name: "Tandem".to_string(),
            labels: vec!["Tandem".to_string(), "cli".to_string()],
        }],
    }
}

#[test]
fn a_typed_project_link_resolves_ignoring_case() {
    let vault = Vault::new("typed-project");
    let notes = vault.notes();
    assert_eq!(
        notes.resolve_with("project:tandem", &names()),
        LinkResolution::Project("Tandem".to_string())
    );
    assert_eq!(
        notes.resolve_with("PROJECT:TANDEM", &names()),
        LinkResolution::Project("Tandem".to_string())
    );
}

#[test]
fn a_typed_label_link_resolves_with_an_alias_or_a_fragment() {
    let vault = Vault::new("typed-label");
    let notes = vault.notes();
    let found = notes.links_with("[[label:cli|the CLI]] and [[Label:CLI#x]]", &names());
    assert_eq!(found.len(), 2);
    assert_eq!(
        found[0].resolution,
        LinkResolution::Label("cli".to_string())
    );
    assert_eq!(
        found[1].resolution,
        LinkResolution::Label("cli".to_string())
    );
}

#[test]
fn an_unknown_typed_name_is_broken() {
    let vault = Vault::new("typed-broken");
    let notes = vault.notes();
    let found = notes.links_with("[[label:nope]]", &names());
    assert_eq!(found[0].resolution, LinkResolution::Broken);
    assert_eq!(found[0].link.target, "label:nope");
    assert_eq!(
        notes.resolve_with("project:cli", &names()),
        LinkResolution::Broken,
        "a label is not a project"
    );
}

#[test]
fn another_prefix_is_still_a_note_target() {
    // Not a typed link: it goes to the note resolver, which finds no note
    // named `foo:bar` and calls it broken, exactly as before typed links. (A
    // colon cannot be staged in a file name on every platform.)
    let vault = Vault::new("typed-other");
    vault.stage("bar.md", "x");
    let notes = vault.notes();
    assert_eq!(
        notes.resolve_with("foo:bar", &names()),
        LinkResolution::Broken
    );
    let found = notes.links_with("[[foo:bar]]", &names());
    assert_eq!(found[0].link.target, "foo:bar");
    assert_eq!(found[0].resolution, LinkResolution::Broken);
}

#[test]
fn a_typed_link_in_a_code_span_is_not_a_link() {
    let vault = Vault::new("typed-code");
    let found = vault.notes().links_with("a `[[label:cli]]` span", &names());
    assert!(found.is_empty());
}

// MARK: - Link targets (the `[[` picker)

#[test]
fn link_targets_give_a_unique_basename_the_bare_target() {
    let vault = Vault::new("targets-bare");
    vault.stage("Alpha.md", "x");
    vault.stage("notes/Beta.md", "x");
    let targets = vault.notes().link_targets();
    let find = |path: &str| {
        targets
            .iter()
            .find(|(note, _)| note == path)
            .map(|(_, target)| target.as_str())
    };
    assert_eq!(find("Alpha.md"), Some("Alpha"));
    assert_eq!(find("notes/Beta.md"), Some("Beta"));
}

#[test]
fn link_targets_give_clashing_basenames_their_path_in_any_case() {
    let vault = Vault::new("targets-clash");
    vault.stage("a/Port.md", "x");
    vault.stage("b/port.md", "x");
    vault.stage("Solo.md", "x");
    let targets = vault.notes().link_targets();
    let find = |path: &str| {
        targets
            .iter()
            .find(|(note, _)| note == path)
            .map(|(_, target)| target.as_str())
    };
    assert_eq!(find("a/Port.md"), Some("a/Port"));
    assert_eq!(find("b/port.md"), Some("b/port"));
    assert_eq!(find("Solo.md"), Some("Solo"));
}

#[test]
fn every_link_target_resolves_back_to_its_own_note() {
    let vault = Vault::new("targets-roundtrip");
    for path in [
        "Top.md",
        "a/Port.md",
        "b/Port.md",
        "b/deep/Port.md",
        "c/Unique.md",
        "c/d/Nested.md",
        "y/Nested Two.md",
        "x/nested two.md",
        "Port.md",
    ] {
        vault.stage(path, "x");
    }
    let notes = vault.notes();
    let targets = notes.link_targets();
    assert_eq!(targets.len(), 9);
    let target_of = |path: &str| {
        targets
            .iter()
            .find(|(note, _)| note == path)
            .map(|(_, target)| target.as_str())
    };
    assert_eq!(target_of("Port.md"), Some("/Port"));
    assert_eq!(target_of("Top.md"), Some("Top"));
    for (path, target) in targets {
        assert_eq!(
            notes.resolve(&target),
            LinkResolution::Resolved(path.clone()),
            "{target} resolves back to {path}"
        );
    }
}

#[test]
fn a_leading_slash_names_the_path_from_the_notes_root() {
    let vault = Vault::new("targets-root-slash");
    vault.stage("Port.md", "root");
    vault.stage("a/Port.md", "nested");
    let notes = vault.notes();

    let root = LinkResolution::Resolved("Port.md".to_string());
    for target in ["/Port", "/port", "/PORT.md"] {
        assert_eq!(notes.resolve(target), root, "{target}");
    }
    assert_eq!(
        notes.resolve("/a/Port"),
        LinkResolution::Resolved("a/Port.md".to_string())
    );
    for target in ["//Port", "/", "Port"] {
        assert_eq!(notes.resolve(target), LinkResolution::Broken, "{target}");
    }
}

#[test]
fn a_leading_slash_never_falls_back_to_the_bare_rule() {
    let vault = Vault::new("targets-root-slash-missing");
    vault.stage("a/Port.md", "nested");
    assert_eq!(vault.notes().resolve("/Port"), LinkResolution::Broken);
}
