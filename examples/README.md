# Examples

Tandem ships the mechanism: the board, the notes store, the MCP server and the CLI. This folder is the policy: agent instructions, skills and pass prompts you copy, edit or ignore. Nothing here is installed by Tandem, and nothing here is required (ADR 0045).

## Tiers

Each tier works without the next.

| Tier | Copy | You get |
| --- | --- | --- |
| 1. Memory | `AGENTS.md`, `agents/scribe.md`, `skills/tandem-scribe` | Orient from the board and notes, leave a handoff comment. |
| 2. Workflow | `skills/tandem-refine`, `skills/tandem-sprint`, `agents/scout.md`, `agents/refiner.md`, `agents/builder.md`, `agents/reviewer.md`, `skills/review-lenses/` | Refine tickets, then run sprints that build, gate and merge them. |
| 3. Upkeep | `skills/tandem-tidy`, `skills/tandem-interview`, `skills/retro` | Board hygiene, the human's decision queue, retrospectives. |

Claude Code users can skip tier 1's setup: this folder is also a Claude Code plugin (`.claude-plugin/plugin.json`, `claude-plugin/`) that installs the connection and every skill and agent here in one step, pinned to the latest release (see `claude-plugin/README.md`).

Also here: `skills/tandem-team` (a roster template: replace it with your own) and general skills (`grilling`, `tdd`, `writing-for-agents`, `domain-modeling`, `diagnosing-bugs`).

## The workflow

```
backlog --refine--> ready --sprint: build--> in-review --gate--> done
                      ^                         |
                      +--- slipped              +--> in-review, assignee human (escalated)
```

- **Refine** (`skills/tandem-refine`, human present): a scout picks each ticket's tier, then the refiner grills, writes the brief with its `Size:` (and, on a UI ticket, its `Look:`), and sets `ready` or parks `on-hold`.
- **Sprint** (`skills/tandem-sprint`): draw up to five `ready` tickets, build each in its own worktree, gate each through the reviewer, fix at most twice, and close with every ticket landed, escalated, slipped or parked.
- **Drain** (`skills/tandem-sprint`, drain mode): the sprint with no cap and no human in the loop, one ticket after another until no `ready` ticket is left, with a circuit breaker after three failures in a row. For a session left to run on its own.
- **Scribe** (`skills/tandem-scribe`): at the end of each pass, a scribe keeps what the pass turned up, in the notes or as a proposed docs change.
- **Upkeep**, on the human's word: tidy the board, clear the human's queue with an interview, run a retro on a session.

## Set up

1. **Start `tandem serve`** (by hand; it is the one process every session talks to), then **point your agent host at its MCP endpoint**, once. Claude Code (`~/.claude.json`):

   ```json
   {"mcpServers": {"tandem": {"type": "http", "url": "http://127.0.0.1:7700/mcp", "headers": {"X-Tandem-Agent": "builder"}}}}
   ```

   opencode (`~/.config/opencode/opencode.json`):

   ```json
   {"mcp": {"tandem": {"type": "remote", "url": "http://127.0.0.1:7700/mcp", "headers": {"X-Tandem-Agent": "builder"}, "oauth": false}}}
   ```

   `TANDEM_HOME` sets the serve process's home (default `~/.tandem`). The `X-Tandem-Agent` header names the actor a request's writes record (lowercase letters, digits, hyphen); without it the server's own actor (`TANDEM_AGENT`, else `human`) is recorded. `TANDEM_AGENT` names the actor of a CLI run; `self` expands to it.
2. **Copy what you want.** Put `AGENTS.md` where your host reads global instructions and the skill folders where it reads skills, or symlink them to this checkout to track it. Agents use the MCP tools only; `tandem-cli` is for you and your scripts.
3. **Check it.** `tandem-cli doctor` prints `{ok, checks}` with the checks `home`, `store`, `notes` and the rest, and exits `0` when healthy.

## What your repo's AGENTS.md names

The tier 2 prompts are generic: they read each repo's own commands and paths from that repo's `AGENTS.md`. Give yours a short section naming what applies:

- the scoped test command, and the checks to run before a push;
- the dev-build recipe for a live check (build, scratch data home, free port), its smoke pass, and its doors (API, CLI);
- the public surface, and how a breaking change to it is marked;
- the CI artifact for a head and how to fetch it, plus the local release build;
- the release procedure;
- the UI files, design tokens, stylesheet, design reference and palettes;
- the layers, the store's writer and schema, the path guards, and the docs.

Tandem's own root `AGENTS.md` (Design, and Build, verify and release in this repo) is a worked example.

## Where things live

- **Store**: `~/.tandem/tandem.db` (SQLite) holds tickets, dependencies, comments, labels and projects. Notes live in `~/.tandem/notes/`.
- **Recovery**: every changed write keeps one previous copy in `tandem.db.bak`. To restore it, journal files first:

  ```sh
  rm -f ~/.tandem/tandem.db-wal ~/.tandem/tandem.db-shm ~/.tandem/tandem.db
  mv ~/.tandem/tandem.db.bak ~/.tandem/tandem.db
  ```

- **Board**: `tandem serve` draws it on `127.0.0.1:7700`. A non-loopback `--host` needs `--allow-unauthenticated` (no authentication, for a network you trust such as a tailnet) or `TANDEM_TOKEN`.
- **CLI**: every verb prints one JSON object; exit `0` success, `1` a domain failure, `2` a usage error. `tandem-cli --help` lists the verbs, and [docs/cli.md](../docs/cli.md) documents them.

## Keeping the examples honest

A test (`examples_tools`) fails when an example names an MCP tool that the server does not expose, so a retired verb cannot linger in a prompt.
