# Tandem

[![CI](https://github.com/gianniacquisto/tandem/actions/workflows/rust.yml/badge.svg?branch=main&event=push)](https://github.com/gianniacquisto/tandem/actions/workflows/rust.yml?query=branch%3Amain+event%3Apush)
[![Release](https://img.shields.io/github/v/release/gianniacquisto/tandem?sort=semver)](https://github.com/gianniacquisto/tandem/releases/latest)
[![Licence](https://img.shields.io/badge/licence-AGPL--3.0--only-6b8f71)](LICENSE)

![The tandem bike](Resources/TandemBike.jpg)

**A board for you and your AI coding agents, in one binary.**

You and your agent share one ticket list: it files tickets you see, and it sees the ones you close. Tickets sit on a board by status and label, with an inbox for what the agents owe you, plus a folder of markdown notes you both read and write. Everything is local: one SQLite database and your own files, with no account and no network.

## Install

```sh
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh
```

This verifies a SHA-256 checksum and installs `tandem` (and a `tandem-cli` link) into `~/.local/bin`. Add that to your PATH if the installer says it is missing. Supported: macOS (Apple silicon and Intel) and Linux (x86_64 and arm64, static musl builds that run on any distro). On Windows, `install.ps1` does the same from Windows PowerShell 5.1 or later (below). To **upgrade**, add `--reinstall` (running the installer again without it leaves your existing install alone), then restart `tandem serve`:

```sh
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh -s -- --reinstall
```

On **Windows**, in PowerShell:

```powershell
irm https://github.com/gianniacquisto/tandem/releases/latest/download/install.ps1 | iex
```

This verifies the same checksum, installs `tandem.exe` into `%LOCALAPPDATA%\Programs\tandem` and adds that folder to your user PATH (no elevation); open a new shell afterwards. To upgrade, stop `tandem serve`, set `$env:TANDEM_VERSION` if you want a version other than the latest, and run the installer saved as a file with `-Reinstall`. See [docs/install-paths.md](docs/install-paths.md).

Your data in `~/.tandem` is never touched by an install, upgrade or uninstall. Pinning a version, uninstalling and macOS notes: [install paths](docs/install-paths.md).

## Run

```sh
tandem serve --open   # the board, in your browser
tandem serve          # also the MCP endpoint for your agent: POST http://127.0.0.1:7700/mcp
tandem doctor         # check that the install and your data are healthy
```

Your data lives in `~/.tandem`.

**Host it for a team.** To run one board for several people, each signing in as themselves with their own agents, see [Self-hosting](docs/self-hosting.md): it covers the server, HTTPS and bootstrapping the first admin.

**Run from source.** These commands use the installed release binary. To build and run your own checkout instead, including the team mode test setup, see [Run from source](CONTRIBUTING.md#run-from-source).

## Connect your agent

`tandem serve` is also the MCP server: agents reach it at `POST http://127.0.0.1:7700/mcp`. Start it by hand and leave it running; an agent session has no Tandem tools while it is down. Register the endpoint with your agent host once.

**Claude Code, as a plugin.** This repository is a plugin marketplace. With `tandem serve` running:

```
/plugin marketplace add gianniacquisto/tandem
/plugin install tandem@tandem
```

The plugin registers the endpoint below, adds the example skills and agents, follows Tandem's releases, and warns at session start when the server is down or out of date. Details: [examples/claude-plugin](examples/claude-plugin/README.md).

**By hand.** Claude Code (`~/.claude.json`, or a project's `.mcp.json`):

```json
{"mcpServers": {"tandem": {"type": "http", "url": "http://127.0.0.1:7700/mcp", "headers": {"X-Tandem-Agent": "claude"}}}}
```

opencode (`~/.config/opencode/opencode.json`):

```json
{"mcp": {"tandem": {"type": "remote", "url": "http://127.0.0.1:7700/mcp", "headers": {"X-Tandem-Agent": "opencode"}, "oauth": false}}}
```

Any other MCP host: a streamable-HTTP server at that URL. The tools it gets are listed in [MCP tools](docs/mcp.md).

The `X-Tandem-Agent` header names the agent a write is recorded under (lowercase letters, digits and hyphens). Without it the write is recorded as the server's own actor, which is `human` unless `TANDEM_AGENT` was set when the server started.

### First run

1. Install, then run `tandem serve --open` and leave it running. The board opens, empty.
2. Register the endpoint with your agent host, as above, and start a new agent session.
3. Ask the agent: "file a Tandem ticket called hello".
4. The ticket appears on the board without a reload.
5. Drag it to Done. Ask the agent to list the open tickets: it is gone from the list.

If the agent cannot see the tools, check that `tandem serve` is running and that the port in the config is the one it printed. If the board reports that the store is a schema this build does not read, an older `tandem serve` is still running: see [upgrading](docs/store.md#upgrading). Agent instructions, skills and prompts to copy are in [examples](examples/).

## How it fits together

```mermaid
flowchart LR
    You([You]) --> Board["tandem serve<br/>board + notes"]
    Agent([AI agent]) --> Board
    Board --> Home[("~/.tandem<br/>SQLite + markdown notes")]
```

Details in [architecture](docs/architecture.md).

## Docs

Start at the [documentation index](docs/README.md). The most used pages:

- Guides: [installing and upgrading](docs/install-paths.md), [self-hosting](docs/self-hosting.md), [reverse proxy](docs/reverse-proxy.md), [store, backup and notes](docs/store.md)
- Reference: [configuration](docs/configuration.md), [CLI](docs/cli.md), [MCP](docs/mcp.md), [HTTP API](docs/http-api.md), [operator API](docs/operator.md)
- Background: [architecture](docs/architecture.md), [ADRs](docs/adr/README.md), [glossary](GLOSSARY.md)
- Help: [troubleshooting](docs/troubleshooting.md), [versions and compatibility](docs/versioning.md), [security policy](SECURITY.md)
- [Contributing](CONTRIBUTING.md) and [releasing](docs/releasing.md)

## Licence

The core is AGPL-3.0-only: see [LICENSE](LICENSE). `examples/` (agent prompts and skills) is MIT: see [examples/LICENSE](examples/LICENSE). Releases up to v2.9.1 stay MIT. The third-party and earlier notices are in [NOTICE.txt](NOTICE.txt).
