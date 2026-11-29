# Configuration reference

Tandem has no configuration file. A run is configured by environment variables and command-line flags, and everything it keeps lives in one folder, the **home**. This page lists every setting in one place. The guides explain when you need each one: [self-hosting](self-hosting.md), [reverse proxy](reverse-proxy.md), [install paths](install-paths.md).

## The home

The home holds the store (`tandem.db`), its rolling backup and the notes (`notes/`). Every command resolves it the same way, first match wins:

1. The `--home <path>` flag, on any verb.
2. The `TANDEM_HOME` environment variable, when it is set and not empty.
3. `~/.tandem` (`%USERPROFILE%\.tandem` on Windows).

A leading `~` in either override is expanded to your home directory, and a relative path is taken from the working directory. `tandem doctor` prints the home it resolved and which of the three named it. What each file in the home is, and which are safe to delete: [the store](store.md#what-lives-in-the-home).

## Environment variables

### Everyday

| Variable | Read by | Default | Meaning |
| --- | --- | --- | --- |
| `TANDEM_HOME` | every command | `~/.tandem` | The home. See [above](#the-home). |
| `TANDEM_AGENT` | `tandem-cli`, `tandem serve` | unset: `human` | The name a write is recorded under. Locally it is the CLI run's actor. Through `TANDEM_SERVER` it is sent as the `X-Tandem-Agent` header. On `tandem serve` it is the server's own actor, used for an `/mcp` call that names none. Blank or whitespace counts as unset. |
| `TANDEM_SERVER` | `tandem-cli` | unset: the local store | The URL of a running `tandem serve`, such as `http://127.0.0.1:7700`. Every verb then runs as one MCP call to `<url>/mcp` instead of opening the store. `serve`, `export`, `import`, `note rename` and `note stats` refuse by name. See [the remote target](cli.md#remote-target). |
| `TANDEM_LOG` | `tandem serve` | `info` | The log filter, in [`RUST_LOG` directive syntax](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html#directives), such as `debug` or `warn,tandem_core=debug`. An invalid value falls back to the default, and the server says so once. The log goes to stdout. |

### Serving to a network

`TANDEM_TOKEN` and `TANDEM_PUBLIC_ORIGIN` matter only when `tandem serve` binds a non-loopback `--host`. On loopback (the default, `127.0.0.1`) the server trusts the machine, ignores `TANDEM_TOKEN` and shows no login page.

| Variable | Read by | Default | Meaning |
| --- | --- | --- | --- |
| `TANDEM_TOKEN` | `tandem serve`, `tandem-cli` | unset | **Serve:** the owner credential, at least 32 characters. Off loopback, every route but `/health`, `/login` and the static assets then wants `Authorization: Bearer <token>`, and a browser signs in once at `/login`. **CLI:** with `TANDEM_SERVER`, sent as the bearer header. The CLI refuses to send it over plain `http://` to a host that is not loopback, and never prints it. |
| `TANDEM_PUBLIC_ORIGIN` | `tandem serve` | unset | The one origin a browser sees behind a TLS proxy, such as `https://board.example.com`. Same rules as [`--public-origin`](#tandem-serve); the flag wins when both are set. It is also what a single sign-on redirect address is built from. |

### Single sign-on

Optional, and only in token mode: with any provider below set, people sign in through it instead of pasting a key. Environment only: none of these is a flag, none is stored, and none is in an export. See [Single sign-on](self-hosting.md#single-sign-on) for the walkthrough.

| Variable | Read by | Default | Meaning |
| --- | --- | --- | --- |
| `TANDEM_SSO_GOOGLE_CLIENT_ID`, `TANDEM_SSO_GOOGLE_CLIENT_SECRET` | `tandem serve` | unset | The Google preset: the OAuth client's id and secret. The issuer is fixed at `https://accounts.google.com`. Set both or neither. |
| `TANDEM_SSO_OIDC_ISSUER`, `TANDEM_SSO_OIDC_CLIENT_ID`, `TANDEM_SSO_OIDC_CLIENT_SECRET` | `tandem serve` | unset | Any OpenID Connect provider (Okta, Entra, Google Workspace, Keycloak, Authentik). The issuer must be `https://`, with no query or fragment, and is compared exactly with the `issuer` in the provider's discovery document. Set all three or none. For a test, `http://localhost` and `http://127.0.0.1` are accepted. |
| `TANDEM_SSO_SESSION_DAYS` | `tandem serve` | `7` | The most a provider sign-in lasts, `1` to `30` days, in addition to the 30 days of disuse every session has. |

Both providers may be set at once; the login page then draws a tile for each. `TANDEM_SSO_GITHUB_*` and `TANDEM_SSO_APPLE_*` are reserved for later providers and read as nothing today. The redirect address a provider needs registered is `<TANDEM_PUBLIC_ORIGIN>/login/sso/google/callback`, or `/login/sso/oidc/callback` for the generic one. The serve calls a provider (discovery, keys and the code exchange) only while one is configured; with none it makes no outbound call.

### The operator API

These open `/operator/v1`, the [operator API](operator.md) a hosting service uses to manage members. Unlike the two above, they apply on any `--host`, loopback included.

| Variable | Read by | Default | Meaning |
| --- | --- | --- | --- |
| `TANDEM_OPERATOR_KEY` | `tandem serve` | unset: `/operator/v1` answers `404` | Opens the [operator API](operator.md) and nothing else. At least 32 characters, and never equal to `TANDEM_TOKEN`. |
| `TANDEM_OPERATOR_KEY_NEXT` | `tandem serve` | unset | A second operator key accepted beside the first, for [rotation without downtime](operator.md#the-key). Only valid when `TANDEM_OPERATOR_KEY` is set. |

Secrets are environment variables, never flags, because a flag shows in a process listing. An empty variable counts as unset everywhere on this page.

### The installer

`install.sh` reads two variables. Its flags do the same and win when both are given.

| Variable | Flag | Default | Meaning |
| --- | --- | --- | --- |
| `TANDEM_INSTALL_DIR` | `--bin-dir <dir>` | `~/.local/bin` | Where `tandem` and the `tandem-cli` link go. Use the same value on every run. |
| `TANDEM_VERSION` | `--version <x.y.z>` | the newest release | The release to install. |

The installer's modes and exit codes are in [install paths](install-paths.md#install-upgrade-reinstall-uninstall).

## Flags

### Every verb

| Flag | Meaning |
| --- | --- |
| `--home <path>` | Use this home for this run. Wins over `TANDEM_HOME`. Ignored under `TANDEM_SERVER`, where the server's home is the one used. |
| `--help`, `-h` | Print the usage of the verb it follows, on stdout, and exit `0`. |
| `--version` | Print the release, such as `tandem 2.7.0`. |

### `tandem serve`

| Flag | Default | Meaning |
| --- | --- | --- |
| `--host <ip>` | `127.0.0.1` | The address to bind. Must be an IP address, not a host name. A non-loopback address needs `TANDEM_TOKEN` or `--allow-unauthenticated`. |
| `--port <port>` | `7700` | The port to bind. `0` asks the OS for a free one, and the server prints the port it got. |
| `--open` | off | Open the board in the system browser once the server is listening. |
| `--public-origin <origin>` | `TANDEM_PUBLIC_ORIGIN` | The origin a browser sends behind a TLS proxy: `https://host[:port]`, lowercase host, no path, no trailing slash, no userinfo. `:443` is dropped. Browser form writes and `/mcp` then accept that origin and no other. The one `http` origin taken is `http://localhost[:port]` or `http://127.0.0.1[:port]`, for a test run of single sign-on. See [reverse proxy](reverse-proxy.md). |
| `--allow-unauthenticated` | off | Bind a non-loopback address with no authentication at all, for a network you trust. Never use it on a public name. |

The server stops on `SIGINT` (Ctrl-C) or `SIGTERM`. A changed setting takes effect at the next start.

Each page the server draws carries its release as `data-version` on `<html>`, so a server left running across an upgrade shows in the browser. A request slower than 500 ms (on any route but `/events` and `/health`) logs a `slow request` warning with its route and latency.

### Start-up refusals

`tandem serve` checks its settings before it binds and exits `2`, with the reason on stderr, when:

- `--host` is not an IP address.
- `--host` is not loopback and neither `TANDEM_TOKEN` nor `--allow-unauthenticated` is given.
- `TANDEM_TOKEN` is set, off loopback, with fewer than 32 characters.
- `--public-origin` or `TANDEM_PUBLIC_ORIGIN` is malformed, or is set while `--host` is loopback.
- `TANDEM_OPERATOR_KEY` or `TANDEM_OPERATOR_KEY_NEXT` has fewer than 32 characters, equals `TANDEM_TOKEN`, or `_NEXT` is set without the first.
- A single sign-on provider is half set (a client id with no secret, an issuer with no client), or is set outside token mode, or with no `TANDEM_PUBLIC_ORIGIN`; the generic issuer is not `https://`; a client secret equals `TANDEM_TOKEN` or the operator key; or `TANDEM_SSO_SESSION_DAYS` is not a whole number from 1 to 30. The line names the variable and never its value.
- `--allow-unauthenticated` is given and the home holds members ([team mode](self-hosting.md)), which it would ignore, or its members cannot be read.

No message ever prints a secret's value.

## Connecting an agent

An agent host needs the endpoint and, optionally, two headers. Ready-made settings for Claude Code and opencode are in the [MCP reference](mcp.md#connect-your-agent).

| Setting | Value |
| --- | --- |
| Transport | MCP, streamable HTTP |
| URL | `http://127.0.0.1:7700/mcp`, or `<public origin>/mcp` for a hosted board |
| `X-Tandem-Agent` header | The name the agent's writes are recorded under: lowercase letters, digits and hyphens. Without it, writes record the server's `TANDEM_AGENT`, else `human`. On a member's personal token the header may only be absent or name that member. |
| `Authorization` header | `Bearer <token>`, needed off loopback: the owner token, or a member's personal token (`tdm_...`) in [team mode](self-hosting.md). |

## Exit codes

Every `tandem` and `tandem-cli` verb uses the same three codes. Results go to stdout as JSON, and errors go to stderr.

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | The request was understood and refused or failed: an unknown ticket, a rule the store enforces, a failed read or write, a remote server that refused the token. |
| `2` | A usage error (an unknown verb or flag, a missing value), or a setting `tandem serve` refuses at start-up. A usage error prints the usage text to stderr; a start-up refusal prints only its reason. |

`tandem doctor` exits `1` when any check fails, and still prints the whole report: each check's `ok` and `detail` say which one failed.
