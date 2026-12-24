# AGENTS.md

The shared rules for working with Tandem (memory, tickets, handoff, naming tickets, prose, git) live in `examples/AGENTS.md`; this file holds only what is this repo's own.

@examples/AGENTS.md

## Work record

The ticket comment log is the only work record, and no pass record, usage report or capture layer sits beside it (ADR 0045). `tandem-cli` is the human's and the scripts' door, documented in `docs/cli.md`.

## Prose

Before filing a comment or opening a PR, run `grep -n $'\u2014' <file>` on what you wrote and expect no hits; for a whole branch, `bash Scripts/check-prose-dash.sh` checks every added line. The dashes already in the tree stay: a prose change does not sweep them.

## Identity

**Identity comes from the spawn site, or the request header.** The actor a write records resolves from `TANDEM_AGENT` in the process that spawned the call (`rust/core/src/store/actor.rs`), and for a call through `tandem serve`'s `/mcp` from the `X-Tandem-Agent` header, else the server's own actor (ADR 0047). The host harness's own subagent dispatch does not set it today, so agent writes there record `human`; that gap is outside this repo, the harness's to close, and no ticket here owns it.

## Handoff

The names are the roster's: `examples/skills/tandem-team/SKILL.md`. The builder hands to `in-review`; the reviewer completes on merge or escalates to `human`.

## Design

`DESIGN.md` at the repo root is the reference for the default, neutral style, taken from [awesome-design-md](https://github.com/VoltAgent/awesome-design-md) (MIT). Read it before drawing a new screen or component. The board ships six styles, `neutral` (the default), `tandem`, `nord`, `gruvbox`, `solarized` and `catppuccin`, each in light and dark (twelve sets), and `rust/core/src/serve/static/tokens.css` stays the source of truth for every colour, space and radius: the style follows `DESIGN.md` for look and feel, and where the two disagree on a value the tokens win. Its marketing-site parts (hero bands, pricing tiers) do not apply to the board.

- **The UI**: Askama templates under `rust/core/templates/`, CSS and JS under `rust/core/src/serve/static/`. A ticket that touches either is a UI ticket.
- **Tokens**: `--space-gutter`, `--space-row`, `--space-control`, `--space-label`, `--radius-card`, `--hairline`, and the colours. The twelve sets (six styles, light and dark) are selected by `data-style` and `data-theme` on `<html>`, so a new token lands in every set with an AA check in each.
- **Refine visuals** are a throwaway prototype in the real board, not a static HTML page. Make a scratch worktree (`git worktree add --detach <scratch dir> origin/main`), edit the real templates, CSS and JS in it, and run that worktree's own script in the background: `SCRATCH_PORT=<free port, never 7700> Scripts/scratch-serve.sh`. It builds, copies `Fixtures/port/Board` into a fresh home and serves on loopback; `SCRATCH_FIXTURE=empty` serves the empty state. The assets are compiled in, so restart it after an edit. A screen that needs sign-in is served by the Token mode recipe below instead. Open it in the browser pane with `preview_start` and its URL, check all twelve sets and the empty, error and long-title states, and leave it running until the human picks. Then describe the picked variant in the brief's `## What` exactly enough to build from, because the prototype does not outlive the pass: stop the server and remove the worktree. Nothing is committed.
- **Markup contract**: `tandem.js` holds the key handlers, and it and the htmx swaps name the template ids and classes.
- **Errors** reach the human in the words of `DomainError::message()` (`rust/core/src/domain/error.rs`); an RPC call carries the same words in `WireError` (`rust/core/src/wire/rpc.rs`).
- **No undo**: completing a ticket has no undo control, only another status write corrects it (ADR 0045), so it counts as a destructive act for the `ux` lens.

## Build, verify and release in this repo

The prompts under `examples/` are generic: where one says the repo's AGENTS.md names a command, a path or a doc, the answer for Tandem is here.

- **Scoped tests**: in `rust/`, `cargo test -p <crate> <filter>`, or `cargo test -p tandem --test <suite>`. The full gates are in `CONTRIBUTING.md` (The gates), and CI runs them on every head sha.
- **Browser suite and UI proof**: the Playwright suite in `e2e/` (Chromium, Firefox and WebKit) runs in the `e2e` job of `.github/workflows/ci.yml` and uploads the `playwright-report` artifact (report, screenshots, traces). A UI ticket's PR adds or extends a `test(...)` in `e2e/tests/board.spec.js` as `CONTRIBUTING.md` (Browser tests) describes, and its `## Live check` names the case and links the run. Firefox and Safari are not checked by hand.
- **Pre-push check**: `bash Scripts/check-prose-dash.sh`, because CI fails on an added em dash (see Prose).
- **Dev build**: `cargo build -p tandem` in your worktree. Serve that binary (`rust/target/debug/tandem`, never the installed `tandem`) in the background, on `TANDEM_HOME="$(mktemp -d)"` and a free `--port` that is never 7700, because the human's own serve holds it.
- **Token mode**: sign-in, people, token or operator work serves with `--host 0.0.0.0` and a generated `TANDEM_TOKEN` (`openssl rand -hex 32`). Open it at `http://localhost:<port>`, because the session cookie is `Secure`. Loopback is the default otherwise.
- **Doors**: a browser flow ends with a smoke pass: open the board and make one write. An MCP tool is called through `/mcp` on the dev serve, and a CLI verb runs against the dev home.
- **Public surface**: the MCP tools with their parameters and answer fields; CLI verbs, flags, output fields and exit codes; environment variables; and the HTTP routes `/health`, `/mcp`, `/events` and `/export`. A PR that renames, removes or changes the meaning of one gets the label `breaking` (`gh pr create --label breaking`), because the release notes list it first (`docs/versioning.md`).
- **CI artifact for a head**: `gh run list --branch <branch> --workflow ci.yml --json databaseId,headSha,conclusion`, matched on `headSha`, then `gh run download <run-id> -n tandem-linux`. A packaging PR uploads all five (`tandem-macos`, `tandem-macos-x86_64`, `tandem-linux`, `tandem-linux-arm64`, `tandem-windows`; `docs/ci.md`, Targets). Any other PR has Linux alone, so build locally on another OS. Run it under a scratch `TANDEM_HOME`. The local build is `cargo build --release -p tandem` in `rust/`.
- **Release**: follow `docs/releasing.md`, which also covers the patch releases that cut themselves. Tag the landed `main` head, push the tag, watch the Release workflow publish, and generate the notes with `Scripts/release-notes.sh vX.Y.Z`. The Claude Code plugin pin follows by itself; check that it did, as `docs/releasing.md` says.
- **Layers**: `rust/core` holds the domain and knows nothing of a UI; `rust/cli` is a face over it; `rust/core/src/serve` is the served HTML face (ADR 0009, ADR 0046).
- **Store**: `rust/core/src/store/` holds the SQL, and `rust/core/src/store/mod.rs` is its one writer. A change to `rust/core/src/store/schema.rs` lands with its numbered migration step in its own transaction (ADR 0031). The rolling backup `tandem.db.bak` is the only sanctioned copy of the database (ADR 0018).
- **Input guards**: shell commands are built in `rust/cli/src/main.rs`. A path built from input stays inside the guards in `rust/core/src/notes/` and `rust/core/src/store/locked.rs`.
- **Docs**: `README.md`, `docs/*.md`, `GLOSSARY.md`, `DESIGN.md`, the `examples/` prompts and skills, and the ADRs in `docs/adr/`.

## Contributor agreement

The PR template's CLA checkbox ([CLA.md](CLA.md)) is required of every author except the copyright holder (`gianniacquisto`) and agents acting under that account. Any other co-maintainer ticks it.

## Agents

The prompts for the passes live in `examples/agents/` (`scout`, `refiner`, `builder`, `reviewer`, `scribe`, one markdown file each, named as nouns) and the procedures they run in `examples/skills/`. A prompt that names a contract states the current one; see [ADR 0045](docs/adr/0045-the-board-and-notes-cut.md). They are generic, so any repo can adopt them, and this repo's own commands and paths live under Design and under Build, verify and release in this repo. The cut retired the bundled agent face and `setup install`, and nothing installs them into a Tandem home.
