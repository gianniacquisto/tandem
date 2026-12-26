//! The design tokens and the stylesheets' colour discipline (CUT-15).
//!
//! Replaces `app/tests/tokens.test.ts` and the colour half of
//! `app/tests/shell.test.ts`: the palette is a fact of the served CSS now, and
//! the check lives where the files do. `tokens.css` owns every colour; a
//! component stylesheet or a template that hard-codes one would drift from the
//! twelve palette sets this test pins.

const TOKENS: &str = include_str!("../src/serve/static/tokens.css");
const APP: &str = include_str!("../src/serve/static/app.css");
const SHELL: &str = include_str!("../templates/shell.html");
const BOARD: &str = include_str!("../templates/board.html");
const SHEET: &str = include_str!("../templates/sheet.html");
const NOTES: &str = include_str!("../templates/notes.html");
const MARKDOWN: &str = include_str!("../templates/markdown.html");

/// The twelve palette sets, in the file's order, keyed by the selector that scopes them.
const NEUTRAL_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#FFFFFF"),
    ("--parchment", "#F6F5F4"),
    ("--sand", "#EDE9E4"),
    ("--shadow", "#C8C4BE"),
    ("--line", "#DDD9D3"),
    ("--ink", "#1A1A1A"),
    ("--ink-dim", "#5D5B54"),
    ("--ink-hint", "#9E9D98"),
    ("--accent", "#5645D4"),
    ("--accent-deep", "#4534B3"),
    ("--ember", "#9A3D00"),
    ("--ember-deep", "#793400"),
    ("--moss", "#1B7F7B"),
    ("--moss-deep", "#146560"),
    ("--sky", "#DCECFA"),
    ("--hill", "#D9F3E1"),
    ("--hill-far", "#E6E0F5"),
    ("--skin", "#FFE8D4"),
    ("--sun", "#F5D75E"),
    ("--wikilink-chip", "#E6E0F5"),
    ("--wikilink-chip-broken", "#FDE0EC"),
    ("--card", "#FFFFFF"),
    ("--tone-moss", "#2A9D99"),
    ("--tone-ember", "#DD5B00"),
    ("--tone-accent", "#5645D4"),
    ("--tone-sun", "#A67C00"),
    ("--tone-skin", "#A8683A"),
    ("--tone-hill", "#168F2E"),
    ("--tone-sky", "#0075DE"),
];

const NEUTRAL_DARK: [(&str, &str); 29] = [
    ("--paper", "#191918"),
    ("--parchment", "#222120"),
    ("--sand", "#2D2B29"),
    ("--shadow", "#0E0E0D"),
    ("--line", "#3A3835"),
    ("--ink", "#EDEBE6"),
    ("--ink-dim", "#A9A59C"),
    ("--ink-hint", "#6F6D67"),
    ("--accent", "#A89DF2"),
    ("--accent-deep", "#CFC8FA"),
    ("--ember", "#F0A070"),
    ("--ember-deep", "#F4B08A"),
    ("--moss", "#5CC4BF"),
    ("--moss-deep", "#7AD3CE"),
    ("--sky", "#1F2D3A"),
    ("--hill", "#1D2F25"),
    ("--hill-far", "#2B2640"),
    ("--skin", "#3A2B20"),
    ("--sun", "#EDE6D3"),
    ("--wikilink-chip", "#2E2A44"),
    ("--wikilink-chip-broken", "#43283A"),
    ("--card", "#2A2927"),
    ("--tone-moss", "#5CC4BF"),
    ("--tone-ember", "#F08A4B"),
    ("--tone-accent", "#A89DF2"),
    ("--tone-sun", "#E5C455"),
    ("--tone-skin", "#D49A6A"),
    ("--tone-hill", "#5CCB78"),
    ("--tone-sky", "#5AAEF0"),
];

const TANDEM_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#F1E9D7"),
    ("--parchment", "#E7DECA"),
    ("--sand", "#D6C9AE"),
    ("--shadow", "#C6B897"),
    ("--line", "#C6B99E"),
    ("--ink", "#211D18"),
    ("--ink-dim", "#655D4E"),
    ("--ink-hint", "#9D9585"),
    ("--accent", "#6E7D6E"),
    ("--accent-deep", "#55604F"),
    ("--ember", "#A9745C"),
    ("--ember-deep", "#8B5A45"),
    ("--moss", "#6C7A66"),
    ("--moss-deep", "#7E8D77"),
    ("--sky", "#CFDDE2"),
    ("--hill", "#B7C4AE"),
    ("--hill-far", "#C8CFBB"),
    ("--skin", "#E4C9A2"),
    ("--sun", "#E5C07B"),
    ("--wikilink-chip", "#DAD6C5"),
    ("--wikilink-chip-broken", "#EFE3D6"),
    ("--card", "#F6F0E2"),
    ("--tone-moss", "#6C7A66"),
    ("--tone-ember", "#A9745C"),
    ("--tone-accent", "#6E7D6E"),
    ("--tone-sun", "#9A7420"),
    ("--tone-skin", "#A07A45"),
    ("--tone-hill", "#5F7A52"),
    ("--tone-sky", "#5E8696"),
];

const TANDEM_DARK: [(&str, &str); 29] = [
    ("--paper", "#23211C"),
    ("--parchment", "#2C2A23"),
    ("--sand", "#3C3930"),
    ("--shadow", "#191712"),
    ("--line", "#494437"),
    ("--ink", "#EDE6D3"),
    ("--ink-dim", "#9C9583"),
    ("--ink-hint", "#6C675A"),
    ("--accent", "#93A48F"),
    ("--accent-deep", "#8A9C86"),
    ("--ember", "#C08A70"),
    ("--ember-deep", "#9E6B54"),
    ("--moss", "#8FA084"),
    ("--moss-deep", "#74856E"),
    ("--sky", "#2A2E28"),
    ("--hill", "#3A4441"),
    ("--hill-far", "#313A36"),
    ("--skin", "#E3C29B"),
    ("--sun", "#EDE6D3"),
    ("--wikilink-chip", "#33362E"),
    ("--wikilink-chip-broken", "#322D27"),
    ("--card", "#2C2A23"),
    ("--tone-moss", "#8FA084"),
    ("--tone-ember", "#C08A70"),
    ("--tone-accent", "#93A48F"),
    ("--tone-sun", "#E0BC70"),
    ("--tone-skin", "#E3C29B"),
    ("--tone-hill", "#8AA67C"),
    ("--tone-sky", "#8FB3C2"),
];

const NORD_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#ECEFF4"),
    ("--parchment", "#E5E9F0"),
    ("--sand", "#D8DEE9"),
    ("--shadow", "#C2CAD9"),
    ("--line", "#CDD4E1"),
    ("--ink", "#2E3440"),
    ("--ink-dim", "#4C566A"),
    ("--ink-hint", "#8C93A1"),
    ("--accent", "#486283"),
    ("--accent-deep", "#4F6376"),
    ("--ember", "#845548"),
    ("--ember-deep", "#914A50"),
    ("--moss", "#8FBCBB"),
    ("--moss-deep", "#56654B"),
    ("--sky", "#D0D9E6"),
    ("--hill", "#DDE5DF"),
    ("--hill-far", "#E1DCE6"),
    ("--skin", "#E6DADA"),
    ("--sun", "#EBCB8B"),
    ("--wikilink-chip", "#D0D9E6"),
    ("--wikilink-chip-broken", "#E3D3D8"),
    ("--card", "#F6F8FB"),
    ("--tone-moss", "#709392"),
    ("--tone-ember", "#BE7B67"),
    ("--tone-accent", "#5E81AC"),
    ("--tone-sun", "#A38D61"),
    ("--tone-skin", "#BE7B67"),
    ("--tone-hill", "#80946E"),
    ("--tone-sky", "#5E81AC"),
];

const NORD_DARK: [(&str, &str); 29] = [
    ("--paper", "#2E3440"),
    ("--parchment", "#3B4252"),
    ("--sand", "#434C5E"),
    ("--shadow", "#242933"),
    ("--line", "#4C566A"),
    ("--ink", "#ECEFF4"),
    ("--ink-dim", "#B4BCCC"),
    ("--ink-hint", "#7E8694"),
    ("--accent", "#92C6D3"),
    ("--accent-deep", "#9BC4C3"),
    ("--ember", "#DFB2A4"),
    ("--ember-deep", "#EBCB8B"),
    ("--moss", "#A3BE8C"),
    ("--moss-deep", "#ACC495"),
    ("--sky", "#3F4A5A"),
    ("--hill", "#45504F"),
    ("--hill-far", "#494656"),
    ("--skin", "#4E454A"),
    ("--sun", "#EBCB8B"),
    ("--wikilink-chip", "#40505D"),
    ("--wikilink-chip-broken", "#4B3D48"),
    ("--card", "#3B4252"),
    ("--tone-moss", "#8FBCBB"),
    ("--tone-ember", "#D08770"),
    ("--tone-accent", "#88C0D0"),
    ("--tone-sun", "#EBCB8B"),
    ("--tone-skin", "#D08770"),
    ("--tone-hill", "#A3BE8C"),
    ("--tone-sky", "#81A1C1"),
];

const GRUVBOX_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#FBF1C7"),
    ("--parchment", "#EBDBB2"),
    ("--sand", "#D5C4A1"),
    ("--shadow", "#BDAE93"),
    ("--line", "#D5C4A1"),
    ("--ink", "#3C3836"),
    ("--ink-dim", "#665C54"),
    ("--ink-hint", "#A29882"),
    ("--accent", "#076678"),
    ("--accent-deep", "#055060"),
    ("--ember", "#A53603"),
    ("--ember-deep", "#9D0006"),
    ("--moss", "#427B58"),
    ("--moss-deep", "#625F0E"),
    ("--sky", "#CAD5B7"),
    ("--hill", "#E1D8A2"),
    ("--hill-far", "#E5CDB6"),
    ("--skin", "#ECCCA0"),
    ("--sun", "#D79921"),
    ("--wikilink-chip", "#CAD5B7"),
    ("--wikilink-chip-broken", "#E8C1A0"),
    ("--card", "#F9F5D7"),
    ("--tone-moss", "#427B58"),
    ("--tone-ember", "#AF3A03"),
    ("--tone-accent", "#076678"),
    ("--tone-sun", "#B57614"),
    ("--tone-skin", "#AF3A03"),
    ("--tone-hill", "#79740E"),
    ("--tone-sky", "#076678"),
];

const GRUVBOX_DARK: [(&str, &str); 29] = [
    ("--paper", "#282828"),
    ("--parchment", "#32302F"),
    ("--sand", "#3C3836"),
    ("--shadow", "#1D2021"),
    ("--line", "#504945"),
    ("--ink", "#EBDBB2"),
    ("--ink-dim", "#B6AB98"),
    ("--ink-hint", "#7D776B"),
    ("--accent", "#97B4AA"),
    ("--accent-deep", "#8EC07C"),
    ("--ember", "#FE9239"),
    ("--ember-deep", "#FB8F82"),
    ("--moss", "#8EC07C"),
    ("--moss-deep", "#B8BB26"),
    ("--sky", "#3A413E"),
    ("--hill", "#454528"),
    ("--hill-far", "#4A3B3F"),
    ("--skin", "#533A25"),
    ("--sun", "#FABD2F"),
    ("--wikilink-chip", "#3A413E"),
    ("--wikilink-chip-broken", "#522F2A"),
    ("--card", "#3C3836"),
    ("--tone-moss", "#8EC07C"),
    ("--tone-ember", "#FE8019"),
    ("--tone-accent", "#83A598"),
    ("--tone-sun", "#FABD2F"),
    ("--tone-skin", "#FE8019"),
    ("--tone-hill", "#B8BB26"),
    ("--tone-sky", "#83A598"),
];

const SOLARIZED_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#FDF6E3"),
    ("--parchment", "#EEE8D5"),
    ("--sand", "#E1DAC3"),
    ("--shadow", "#93A1A1"),
    ("--line", "#DDD6C1"),
    ("--ink", "#073642"),
    ("--ink-dim", "#50656B"),
    ("--ink-hint", "#959F9B"),
    ("--accent", "#1C679B"),
    ("--accent-deep", "#575C9E"),
    ("--ember", "#A93F10"),
    ("--ember-deep", "#B72B29"),
    ("--moss", "#2AA198"),
    ("--moss-deep", "#596800"),
    ("--sky", "#D2E1E0"),
    ("--hill", "#E5E3B6"),
    ("--hill-far", "#E0DBDD"),
    ("--skin", "#F3D4BA"),
    ("--sun", "#B58900"),
    ("--wikilink-chip", "#D2E1E0"),
    ("--wikilink-chip-broken", "#F6CFBF"),
    ("--card", "#FFFBEE"),
    ("--tone-moss", "#2AA198"),
    ("--tone-ember", "#CB4B16"),
    ("--tone-accent", "#268BD2"),
    ("--tone-sun", "#B58900"),
    ("--tone-skin", "#CB4B16"),
    ("--tone-hill", "#859900"),
    ("--tone-sky", "#268BD2"),
];

const SOLARIZED_DARK: [(&str, &str); 29] = [
    ("--paper", "#002B36"),
    ("--parchment", "#073642"),
    ("--sand", "#0F4350"),
    ("--shadow", "#001F27"),
    ("--line", "#1A4B58"),
    ("--ink", "#EEE8D5"),
    ("--ink-dim", "#93A1A1"),
    ("--ink-hint", "#587276"),
    ("--accent", "#5AA6DB"),
    ("--accent-deep", "#989CD5"),
    ("--ember", "#DB8E6C"),
    ("--ember-deep", "#EC817F"),
    ("--moss", "#2AA198"),
    ("--moss-deep", "#96A824"),
    ("--sky", "#083E55"),
    ("--hill", "#1B412B"),
    ("--hill-far", "#163952"),
    ("--skin", "#293130"),
    ("--sun", "#B58900"),
    ("--wikilink-chip", "#083E55"),
    ("--wikilink-chip-broken", "#2C2C35"),
    ("--card", "#073642"),
    ("--tone-moss", "#2AA198"),
    ("--tone-ember", "#CE5524"),
    ("--tone-accent", "#268BD2"),
    ("--tone-sun", "#B58900"),
    ("--tone-skin", "#CE5524"),
    ("--tone-hill", "#859900"),
    ("--tone-sky", "#268BD2"),
];

const CATPPUCCIN_LIGHT: [(&str, &str); 29] = [
    ("--paper", "#EFF1F5"),
    ("--parchment", "#E6E9EF"),
    ("--sand", "#DCE0E8"),
    ("--shadow", "#BCC0CC"),
    ("--line", "#CCD0DA"),
    ("--ink", "#4C4F69"),
    ("--ink-dim", "#5A5D6E"),
    ("--ink-hint", "#9698A4"),
    ("--accent", "#7831D3"),
    ("--accent-deep", "#4B58A5"),
    ("--ember", "#A1400B"),
    ("--ember-deep", "#BA0F31"),
    ("--moss", "#179299"),
    ("--moss-deep", "#2B6C1E"),
    ("--sky", "#C5D5F5"),
    ("--hill", "#CCE1CD"),
    ("--hill-far", "#DACCF4"),
    ("--skin", "#F2D5C6"),
    ("--sun", "#DF8E1D"),
    ("--wikilink-chip", "#DACCF4"),
    ("--wikilink-chip-broken", "#E9C4CF"),
    ("--card", "#FFFFFF"),
    ("--tone-moss", "#179299"),
    ("--tone-ember", "#F6610B"),
    ("--tone-accent", "#8839EF"),
    ("--tone-sun", "#CC821A"),
    ("--tone-skin", "#D67474"),
    ("--tone-hill", "#40A02B"),
    ("--tone-sky", "#1E66F5"),
];

const CATPPUCCIN_DARK: [(&str, &str); 29] = [
    ("--paper", "#1E1E2E"),
    ("--parchment", "#181825"),
    ("--sand", "#313244"),
    ("--shadow", "#11111B"),
    ("--line", "#45475A"),
    ("--ink", "#CDD6F4"),
    ("--ink-dim", "#A6ADC8"),
    ("--ink-hint", "#70748A"),
    ("--accent", "#CBA6F7"),
    ("--accent-deep", "#B4BEFE"),
    ("--ember", "#FAB387"),
    ("--ember-deep", "#F38BA8"),
    ("--moss", "#94E2D5"),
    ("--moss-deep", "#A6E3A1"),
    ("--sky", "#333C57"),
    ("--hill", "#394545"),
    ("--hill-far", "#413956"),
    ("--skin", "#4A3C40"),
    ("--sun", "#F9E2AF"),
    ("--wikilink-chip", "#413956"),
    ("--wikilink-chip-broken", "#493446"),
    ("--card", "#313244"),
    ("--tone-moss", "#94E2D5"),
    ("--tone-ember", "#FAB387"),
    ("--tone-accent", "#CBA6F7"),
    ("--tone-sun", "#F9E2AF"),
    ("--tone-skin", "#F2CDCD"),
    ("--tone-hill", "#A6E3A1"),
    ("--tone-sky", "#89B4FA"),
];
/// The geometry, motion and layout scale, in the file's order.
const SCALE: [&str; 19] = [
    "--shadow-offset",
    "--space-panel",
    "--hairline",
    "--radius-checkbox",
    "--radius-control",
    "--radius-card",
    "--space-gutter",
    "--space-row",
    "--space-control",
    "--space-label",
    "--space-chip",
    "--motion-insert",
    "--motion-toggle",
    "--motion-remove",
    "--window-floor",
    "--font-body",
    "--font-mono",
    "--text-ui",
    "--text-body",
];

/// The declaration block a palette's selector opens.
fn palette(selector: &str) -> &'static str {
    let start = TOKENS
        .find(&format!("{selector} {{"))
        .unwrap_or_else(|| panic!("tokens.css carries {selector}"));
    let rest = &TOKENS[start..];
    let open = rest.find('{').unwrap() + 1;
    let close = rest.find('}').unwrap();
    &rest[open..close]
}

const SELECTORS: [(&str, &str); 12] = [
    (
        "neutral light",
        r#"html[data-style="neutral"][data-theme="light"]"#,
    ),
    (
        "neutral dark",
        r#"html[data-style="neutral"][data-theme="dark"]"#,
    ),
    (
        "tandem light",
        r#"html[data-style="tandem"][data-theme="light"]"#,
    ),
    (
        "tandem dark",
        r#"html[data-style="tandem"][data-theme="dark"]"#,
    ),
    (
        "nord light",
        r#"html[data-style="nord"][data-theme="light"]"#,
    ),
    ("nord dark", r#"html[data-style="nord"][data-theme="dark"]"#),
    (
        "gruvbox light",
        r#"html[data-style="gruvbox"][data-theme="light"]"#,
    ),
    (
        "gruvbox dark",
        r#"html[data-style="gruvbox"][data-theme="dark"]"#,
    ),
    (
        "solarized light",
        r#"html[data-style="solarized"][data-theme="light"]"#,
    ),
    (
        "solarized dark",
        r#"html[data-style="solarized"][data-theme="dark"]"#,
    ),
    (
        "catppuccin light",
        r#"html[data-style="catppuccin"][data-theme="light"]"#,
    ),
    (
        "catppuccin dark",
        r#"html[data-style="catppuccin"][data-theme="dark"]"#,
    ),
];

fn pins(label: &str, selector: &str, expected: &[(&str, &str)]) {
    let block = palette(selector);
    for (name, value) in expected {
        let entry = format!("{name}: {value};");
        assert!(block.contains(&entry), "{label} carries {entry}");
    }
    let declared = block
        .lines()
        .filter(|l| l.trim_start().starts_with("--"))
        .count();
    assert_eq!(
        declared,
        expected.len(),
        "{label} declares only its pinned tokens"
    );
}

#[test]
fn tokens_pin_every_value_in_all_palettes() {
    pins("neutral light", SELECTORS[0].1, &NEUTRAL_LIGHT);
    pins("neutral dark", SELECTORS[1].1, &NEUTRAL_DARK);
    pins("tandem light", SELECTORS[2].1, &TANDEM_LIGHT);
    pins("tandem dark", SELECTORS[3].1, &TANDEM_DARK);
    pins("nord light", SELECTORS[4].1, &NORD_LIGHT);
    pins("nord dark", SELECTORS[5].1, &NORD_DARK);
    pins("gruvbox light", SELECTORS[6].1, &GRUVBOX_LIGHT);
    pins("gruvbox dark", SELECTORS[7].1, &GRUVBOX_DARK);
    pins("solarized light", SELECTORS[8].1, &SOLARIZED_LIGHT);
    pins("solarized dark", SELECTORS[9].1, &SOLARIZED_DARK);
    pins("catppuccin light", SELECTORS[10].1, &CATPPUCCIN_LIGHT);
    pins("catppuccin dark", SELECTORS[11].1, &CATPPUCCIN_DARK);
}

#[test]
fn all_palettes_declare_the_same_token_names() {
    for set in [
        &NEUTRAL_DARK[..],
        &TANDEM_LIGHT[..],
        &TANDEM_DARK[..],
        &NORD_LIGHT[..],
        &NORD_DARK[..],
        &GRUVBOX_LIGHT[..],
        &GRUVBOX_DARK[..],
        &SOLARIZED_LIGHT[..],
        &SOLARIZED_DARK[..],
        &CATPPUCCIN_LIGHT[..],
        &CATPPUCCIN_DARK[..],
    ] {
        let names: Vec<_> = set.iter().map(|(n, _)| *n).collect();
        let first: Vec<_> = NEUTRAL_LIGHT.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, first);
    }
}

#[test]
fn neutral_light_is_the_default_before_a_theme_attribute_is_set() {
    // A checkout may carry the file with CRLF line ends.
    let tokens = TOKENS.replace("\r\n", "\n");
    assert!(tokens.contains(":root,\nhtml[data-style=\"neutral\"][data-theme=\"light\"] {"));
}

#[test]
fn tokens_pin_the_geometry_and_motion_scale() {
    for name in SCALE {
        assert!(
            TOKENS.contains(&format!("{name}: ")),
            "tokens.css declares {name}"
        );
    }
}

/// TAN-991: the columns carry no tint, and the card's offset shadow has one
/// source, `:root`, which follows every palette through `--line`.
#[test]
fn no_set_tints_a_column_and_the_offset_shadow_is_one_root_token() {
    assert!(!TOKENS.contains("--tint-"), "tokens.css defines --tint-");
    assert!(!APP.contains("--tint-") && !APP.contains("--col-tint"));
    let tokens = TOKENS.replace("\r\n", "\n");
    let start = tokens.find("\n:root {").expect(":root");
    let root = &tokens[start..start + tokens[start..].find("\n}").unwrap()];
    assert!(root.contains("--shadow-offset: 3px 3px 0 var(--line);"));
    assert_eq!(TOKENS.matches("--shadow-offset:").count(), 1);
}

/// TAN-863: the panel padding is one shared scale token (the scale lives in
/// `:root`, so every palette inherits it); `.menu__panel` uses it with the
/// viewport clamp, and the rename panel anchors to its own button.
#[test]
fn menu_panel_uses_the_panel_token_and_the_gutter_clamp() {
    assert!(TOKENS.contains("--space-panel: 12px;"));
    let rules = app_rules();
    let body = |sel: &str| {
        rules
            .iter()
            .find(|(s, _)| s == sel)
            .unwrap_or_else(|| panic!("{sel} rule"))
            .1
            .clone()
    };
    let panel = body(".menu__panel");
    assert!(panel.contains("padding: var(--space-panel);"));
    assert!(panel.contains("max-width: calc(100vw - 2 * var(--space-gutter));"));
    assert!(body(".row-menu").contains("position: relative;"));
    assert!(NOTES.contains("menu__panel row-menu__panel"));
}

fn channel(hex: &str, at: usize) -> f64 {
    let v = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(hex: &str) -> f64 {
    0.2126 * channel(hex, 1) + 0.7152 * channel(hex, 3) + 0.0722 * channel(hex, 5)
}

fn contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn value<'a>(set: &'a [(&'a str, &'a str)], name: &str) -> &'a str {
    set.iter().find(|(n, _)| *n == name).unwrap().1
}

/// AA for the neutral palettes and the four published ones: text is 4.5:1 on every surface, page ground
/// and card it can sit on, and a label dot is 3:1 on the card. The tandem
/// palettes are the frozen cutover values and are not held to this bar.
#[test]
fn neutral_and_published_palettes_meet_aa_on_surfaces_columns_and_cards() {
    for (label, set) in [
        ("neutral light", &NEUTRAL_LIGHT[..]),
        ("neutral dark", &NEUTRAL_DARK[..]),
        ("nord light", &NORD_LIGHT[..]),
        ("nord dark", &NORD_DARK[..]),
        ("gruvbox light", &GRUVBOX_LIGHT[..]),
        ("gruvbox dark", &GRUVBOX_DARK[..]),
        ("solarized light", &SOLARIZED_LIGHT[..]),
        ("solarized dark", &SOLARIZED_DARK[..]),
        ("catppuccin light", &CATPPUCCIN_LIGHT[..]),
        ("catppuccin dark", &CATPPUCCIN_DARK[..]),
    ] {
        let surfaces: Vec<&str> = set
            .iter()
            .filter(|(n, _)| matches!(*n, "--paper" | "--parchment" | "--card"))
            .map(|(n, _)| *n)
            .collect();
        for text in [
            "--ink",
            "--ink-dim",
            "--accent",
            "--accent-deep",
            "--ember",
            "--ember-deep",
            "--moss-deep",
        ] {
            for surface in &surfaces {
                let ratio = contrast(value(set, text), value(set, surface));
                assert!(ratio >= 4.5, "{label}: {text} on {surface} is {ratio:.2}");
            }
        }
        for (name, dot) in set.iter().filter(|(n, _)| n.starts_with("--tone-")) {
            let ratio = contrast(dot, value(set, "--card"));
            assert!(ratio >= 3.0, "{label}: {name} on the card is {ratio:.2}");
        }
    }
}

/// TAN-974: `.banner--notice` writes `--accent-deep` on `--parchment`. This one
/// pair is held to AA in the tandem sets, which the test above leaves out.
#[test]
fn tandem_notice_banner_text_meets_aa_on_parchment() {
    for (label, set) in [
        ("tandem light", &TANDEM_LIGHT[..]),
        ("tandem dark", &TANDEM_DARK[..]),
    ] {
        let ratio = contrast(value(set, "--accent-deep"), value(set, "--parchment"));
        assert!(
            ratio >= 4.5,
            "{label}: --accent-deep on --parchment is {ratio:.2}"
        );
    }
}

/// The board's scrollbar thumb is drawn in `--ink-dim` (WCAG 1.4.11): it must
/// reach 3:1 against `--paper` in every one of the twelve palette sets.
#[test]
fn board_scrollbar_thumb_token_reaches_three_to_one_on_paper_in_every_palette() {
    for (label, set) in [
        ("neutral light", &NEUTRAL_LIGHT[..]),
        ("neutral dark", &NEUTRAL_DARK[..]),
        ("tandem light", &TANDEM_LIGHT[..]),
        ("tandem dark", &TANDEM_DARK[..]),
        ("nord light", &NORD_LIGHT[..]),
        ("nord dark", &NORD_DARK[..]),
        ("gruvbox light", &GRUVBOX_LIGHT[..]),
        ("gruvbox dark", &GRUVBOX_DARK[..]),
        ("solarized light", &SOLARIZED_LIGHT[..]),
        ("solarized dark", &SOLARIZED_DARK[..]),
        ("catppuccin light", &CATPPUCCIN_LIGHT[..]),
        ("catppuccin dark", &CATPPUCCIN_DARK[..]),
    ] {
        let ratio = contrast(value(set, "--ink-dim"), value(set, "--paper"));
        assert!(ratio >= 3.0, "{label}: --ink-dim on --paper is {ratio:.2}");
    }
}

/// TAN-986: a notes tab's folder is the one visible mark that tells two tabs
/// with one name apart, so it is drawn in `--ink-dim` (idle and selected), and a
/// hovered tab takes `--ink` for its name and its folder. Both grounds reach AA
/// in all twelve sets: `--ink-dim` on the idle strip and the selected tab, and
/// `--ink` on the hover ground.
#[test]
fn notes_tab_folder_reads_ink_dim_and_turns_to_ink_on_hover() {
    let folder = app_rules()
        .into_iter()
        .find(|(sel, _)| sel == ".note-tabs__folder")
        .expect("the folder rule")
        .1;
    assert!(folder.contains("color: var(--ink-dim);"), "{folder}");
    assert!(!folder.contains("var(--shadow)"), "{folder}");
    let hover = app_rules()
        .into_iter()
        .find(|(sel, _)| {
            sel.contains(".note-tabs__item:hover .note-tabs__tab")
                && sel.contains(".note-tabs__item:hover .note-tabs__folder")
        })
        .expect("a hover rule that names the tab and the folder")
        .1;
    assert!(hover.contains("color: var(--ink);"), "{hover}");

    for (label, set) in [
        ("neutral light", &NEUTRAL_LIGHT[..]),
        ("neutral dark", &NEUTRAL_DARK[..]),
        ("tandem light", &TANDEM_LIGHT[..]),
        ("tandem dark", &TANDEM_DARK[..]),
        ("nord light", &NORD_LIGHT[..]),
        ("nord dark", &NORD_DARK[..]),
        ("gruvbox light", &GRUVBOX_LIGHT[..]),
        ("gruvbox dark", &GRUVBOX_DARK[..]),
        ("solarized light", &SOLARIZED_LIGHT[..]),
        ("solarized dark", &SOLARIZED_DARK[..]),
        ("catppuccin light", &CATPPUCCIN_LIGHT[..]),
        ("catppuccin dark", &CATPPUCCIN_DARK[..]),
    ] {
        for ground in ["--parchment", "--paper"] {
            let ratio = contrast(value(set, "--ink-dim"), value(set, ground));
            assert!(ratio >= 4.5, "{label}: --ink-dim on {ground} is {ratio:.2}");
        }
        let ratio = contrast(value(set, "--ink"), value(set, "--sand"));
        assert!(ratio >= 4.5, "{label}: --ink on --sand is {ratio:.2}");
    }
}

/// The first raw colour literal a stylesheet holds, if any: a hex value,
/// `rgb()` or `hsl()`. A selector's `#id` is not a colour, and the check reads a
/// hex run only when it is three, six or eight digits long and ends at a
/// boundary.
fn raw_colour(source: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'#' {
            let start = index + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            let digits = end - start;
            if matches!(digits, 3 | 6 | 8) {
                let boundary = bytes
                    .get(end)
                    .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'-');
                if boundary {
                    return Some(source[index..end].to_string());
                }
            }
            index = end;
            continue;
        }
        if bytes[index..].starts_with(b"rgb(") {
            return Some("rgb(".to_string());
        }
        if bytes[index..].starts_with(b"hsl(") {
            return Some("hsl(".to_string());
        }
        index += 1;
    }
    None
}

#[test]
fn component_stylesheets_and_templates_name_no_raw_colour() {
    for (name, source) in [
        ("app.css", APP),
        ("shell.html", SHELL),
        ("board.html", BOARD),
        ("sheet.html", SHEET),
        ("notes.html", NOTES),
        ("markdown.html", MARKDOWN),
    ] {
        assert_eq!(
            raw_colour(source),
            None,
            "{name} hard-codes a colour instead of reading a token"
        );
    }
}

/// Every style `theme.js` registers has a picker button and both sets, and the
/// reverse: registration is exactly the three files.
#[test]
fn style_registration_agrees_across_theme_js_shell_and_tokens() {
    const THEME_JS: &str = include_str!("../src/serve/static/theme.js");
    let line = THEME_JS
        .lines()
        .find(|l| l.contains("var STYLES = ["))
        .expect("theme.js declares STYLES");
    let styles: Vec<String> = line[line.find('[').unwrap() + 1..line.find(']').unwrap()]
        .split(',')
        .map(|s| s.trim().trim_matches('\'').to_string())
        .collect();
    assert_eq!(styles.len(), 6, "the board ships six styles");

    let marker = "data-theme-style=\"";
    let buttons: Vec<String> = SHELL
        .split(marker)
        .skip(1)
        .map(|rest| rest[..rest.find('"').unwrap()].to_string())
        .collect();

    let mut in_tokens: Vec<String> = Vec::new();
    for part in TOKENS.split("html[data-style=\"").skip(1) {
        let name = part[..part.find('"').unwrap()].to_string();
        if !in_tokens.contains(&name) {
            in_tokens.push(name);
        }
    }
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    assert_eq!(sorted(&styles), sorted(&buttons), "theme.js and shell.html");
    assert_eq!(
        sorted(&styles),
        sorted(&in_tokens),
        "theme.js and tokens.css"
    );
    for style in &styles {
        for mode in ["light", "dark"] {
            let selector = format!("html[data-style=\"{style}\"][data-theme=\"{mode}\"]");
            palette(&selector);
        }
    }
}

/// Every `(selector, body)` rule in the shipped `app.css`.
fn app_rules() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = APP;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let head = rest[..open].rsplit("*/").next().unwrap_or("").trim();
        out.push((head.to_string(), rest[open + 1..open + close].to_string()));
        rest = &rest[open + close + 1..];
    }
    out
}

fn sheet_rules() -> Vec<(String, String)> {
    app_rules()
        .into_iter()
        .filter(|(sel, _)| sel.contains(".sheet"))
        .collect()
}

#[test]
fn the_sheet_names_only_the_two_type_tokens() {
    for (sel, body) in sheet_rules() {
        if sel == ".sheet__title" || sel == ".sheet__close" {
            continue;
        }
        for decl in body.split(';') {
            if let Some(v) = decl.trim().strip_prefix("font-size:") {
                let v = v.trim();
                assert!(
                    v == "var(--text-ui)" || v == "var(--text-body)",
                    "{sel} sets font-size: {v}"
                );
            }
        }
    }
}

#[test]
fn the_sheet_box_includes_its_border() {
    assert!(
        sheet_rules()
            .iter()
            .any(|(sel, body)| sel == ".sheet" && body.contains("box-sizing: border-box")),
        ".sheet declares box-sizing: border-box"
    );
}

#[test]
fn the_sheet_select_draws_no_native_arrow() {
    assert!(
        sheet_rules()
            .iter()
            .any(|(sel, body)| sel == ".sheet__select" && body.contains("appearance: none")),
        ".sheet__select declares appearance: none"
    );
}

#[test]
fn the_sheet_status_dot_and_the_board_column_share_one_status_map() {
    let rules = app_rules();
    for status in [
        "backlog",
        "on-hold",
        "ready",
        "in-progress",
        "in-review",
        "done",
    ] {
        assert!(
            rules.iter().any(|(sel, body)| {
                sel.contains(".board__column")
                    && sel.contains(".sheet__status-dot")
                    && sel.contains(&format!("data-status=\"{status}\""))
                    && body.contains("--status-tone:")
            }),
            "{status} is in the shared status map"
        );
    }
    assert!(
        sheet_rules()
            .iter()
            .any(|(sel, body)| sel == ".sheet__status-dot" && body.contains("var(--status-tone")),
        ".sheet__status-dot paints from --status-tone"
    );
    for (sel, body) in sheet_rules() {
        assert!(!body.contains("--chip"), "{sel} still sets --chip");
        if sel.contains(".sheet__status-dot") {
            for raw in ["--ember-deep", "--accent-deep", "--moss"] {
                assert!(!body.contains(raw), "{sel} paints with {raw}");
            }
        }
    }
}
