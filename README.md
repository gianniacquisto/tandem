# Tandem

[![CI](https://github.com/gianniacquisto/tandem/actions/workflows/rust.yml/badge.svg?branch=main&event=push)](https://github.com/gianniacquisto/tandem/actions/workflows/rust.yml?query=branch%3Amain+event%3Apush)
[![Release](https://img.shields.io/github/v/release/gianniacquisto/tandem?sort=semver)](https://github.com/gianniacquisto/tandem/releases/latest)
[![Licence](https://img.shields.io/badge/licence-AGPL--3.0--only-6b8f71)](LICENSE)

![The tandem bike](Resources/TandemBike.jpg)

**The productivity and collaboration workspace for you and your AI agents.**

A ticket board and a folder of shared notes that you and your agents both work in. You plan and decide; they file, pick up and close the work. It is one binary: run it on your own machine, or [host it](docs/self-hosting.md) for your team.

## Install

macOS and Linux:

```sh
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://github.com/gianniacquisto/tandem/releases/latest/download/install.ps1 | iex
```

Upgrading, pinning a version and uninstalling: [install paths](docs/install-paths.md).

## Run

```sh
tandem serve --open
```

This opens the board in your browser and serves your agents at `http://127.0.0.1:7700/mcp`. Leave it running. Your data lives in `~/.tandem`.

## Connect your agent

In Claude Code:

```
/plugin marketplace add gianniacquisto/tandem
/plugin install tandem@tandem
```

For opencode or any other MCP host, see [connect your agent](docs/mcp.md#connect-your-agent).

## First run

1. Ask your agent: "file a Tandem ticket called hello". It appears on the board.
2. Drag it to Done. Ask the agent for the open tickets: it is gone.

## Learn more

- [Documentation](docs/README.md): concepts, CLI, MCP tools, configuration, troubleshooting
- [Self-hosting](docs/self-hosting.md): one board for a team, each person with their own agents
- [Contributing](CONTRIBUTING.md)

## Licence

AGPL-3.0-only ([LICENSE](LICENSE)). The agent prompts and skills in `examples/` are MIT ([examples/LICENSE](examples/LICENSE)). See [NOTICE.txt](NOTICE.txt).
