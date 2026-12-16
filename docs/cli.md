# CLI reference

`tandem-cli` reads and writes the board from a shell or a script. It is the same executable as `tandem`: the installer links one name to the other, so `tandem doctor` and `tandem-cli doctor` are the same command. The words used here (ticket, ref, project, label, status, block) are explained in [concepts](concepts.md).

Agents normally use the [MCP tools](mcp.md) instead. Every agent verb below has an MCP tool with the same rules and the same answer.

## Conventions

- **Output.** Every verb prints one JSON object on stdout. Errors go to stderr as one line of plain text.
- **Exit codes.** `0` success, `1` the request was refused or failed, `2` a usage error. See [configuration](configuration.md#exit-codes).
- **Tickets** are named with `--id`, which takes a ref (`TAN-42`, any case) or a UUID.
- **Reading from stdin.** A flag documented as `<string|->` reads its value from stdin when given `-`, for long or multi-line text.
- **`self`.** Where a flag takes `self`, it means the name in `TANDEM_AGENT`. It is refused when `TANDEM_AGENT` is unset.
- **Empty string.** `--assignee ""` clears the assignee. On `ticket list`, `--assignee ""` and `--label ""` select the tickets with no assignee or no label.
- **Help.** `tandem-cli --help` prints every verb; `--help` after any verb or group prints that one's usage, such as `tandem-cli ticket set --help`.
- **Home.** Every verb takes `--home <path>`. See [configuration](configuration.md#the-home).
- **Remote.** With `TANDEM_SERVER` set, verbs run against a running server. See [remote target](#remote-target).

## Synopsis

Every agent verb at a glance. `tandem-cli --help` prints the same text. Each verb is detailed below.

```sh
tandem-cli ticket list [--filter open|done|all] [--status <value[,value]>]
                       [--assignee <name|self>] [--project <name>] [--label <name>]
                       [--text <string>]
                       [--archived] [--blocked]
tandem-cli ticket show --id <id>
tandem-cli ticket add --title <string> [--status <value>] [--assignee <name|self>]
                      [--project <name>] [--label <name>] [--origin <name|self>]
                      [--description <string|->]
tandem-cli ticket set --id <id> [--title <string>] [--status <value>]
                      [--assignee <name|self>] [--description <string|->]
                      [--append-description <string|->]
tandem-cli ticket move --id <id> [--label <name>] [--index <number>]
tandem-cli ticket block --id <id> --on <id>
tandem-cli ticket unblock --id <id> [--on <id>]
tandem-cli ticket complete --id <id>
tandem-cli ticket archive [--id <id>]
tandem-cli ticket comment add --id <id> [--author <name>] --body <string|->
tandem-cli ticket comment list --id <id>

tandem-cli label list
tandem-cli label add --name <name> --project <name>
tandem-cli label rename --from <name> --to <name> [--project <name>]
tandem-cli label delete --name <name>
tandem-cli label move --name <name> [--index <number>]
tandem-cli project list
tandem-cli project add --name <name> [--abbr <key>]
tandem-cli project rename --from <name> --to <name> [--abbr <key>]
tandem-cli project delete --name <name>

tandem-cli note rename --from <path> --to <path>
tandem-cli note stats [--project <name>]
tandem-cli note links
tandem-cli doctor
tandem-cli update [--check] [--version <x.y.z>] [--force]
```

## Example

A short session:

```sh
$ tandem-cli project add --name Website --abbr WEB
{"projects":[{"name":"Website","key":"WEB","labels":[]}]}
$ tandem-cli ticket add --title "Fix the login button" --project Website
{"archived":false,"assignee":null,...,"ref":"WEB-1","status":"backlog","title":"Fix the login button"}
$ echo "Root cause is the click handler." | tandem-cli ticket comment add --id WEB-1 --body -
{"at":"2026-11-21T13:34:42Z","author":"","body":"Root cause is the click handler."}
$ tandem-cli ticket complete --id WEB-1
```

## Tickets

### ticket list

Lists tickets in stored order (the order the board draws), as summaries.

```
tandem-cli ticket list [--filter open|done|all] [--status <value[,value]>]
                       [--assignee <name|self>] [--project <name>] [--label <name>]
                       [--text <string>] [--archived] [--blocked]
```

| Flag | Default | Meaning |
| --- | --- | --- |
| `--filter` | `open` | `open`, `done` or `all`. Archived tickets are left out of all three. |
| `--status` | any | One status, or several separated by commas: `--status ready,in-progress`. |
| `--assignee` | any | An exact name, `self`, or `""` for unassigned tickets. |
| `--project` | any | Only this project's tickets. |
| `--label` | any | Only this label's tickets, or `""` for tickets with no label. |
| `--text` | none | A substring of the title or description, ignoring case and accents, or a ticket's ref (`TAN-42`, any case) or number (`42`, within `--project` when set). |
| `--archived` | off | Alone, lists the archive instead. With another filter, adds archived tickets to it. |
| `--blocked` | off | Only tickets waiting on an open blocker. Combines with every other flag. |

Answers `{"tickets": [...]}`. Each row carries every ticket field except the body, which is replaced by `descriptionLength`. Use `ticket show` for the description.

### ticket show

Shows one ticket whole, including its description.

```
tandem-cli ticket show --id <id>
```

Answers the ticket: `id`, `ref`, `number`, `title`, `description`, `project`, `label`, `status`, `assignee`, `origin`, `blocked`, `blockedBy`, `blockedReason`, `blocks`, `archived`, `done`, `link`, `createdAt` and `completedAt`. `blockedReason` is the text of the description's `## Blocked on` section, if it has one.

### ticket add

Files a new ticket, on top of its project.

```
tandem-cli ticket add --title <string> [--project <name>] [--label <name>] [--status <value>]
                      [--assignee <name|self>] [--origin <name|self>] [--description <string|->]
```

| Flag | Default | Meaning |
| --- | --- | --- |
| `--title` | required | One line. |
| `--project` | the label's project | The project. Required unless `--label` names a label, which implies it. With neither, the verb fails and lists the projects. |
| `--label` | none | A label in that project. |
| `--status` | `backlog` | Any status. |
| `--assignee` | none | A name, or `self`. |
| `--origin` | `human` | Who filed it: a name, or `self`. Never changes afterwards. |
| `--description` | none | The markdown body, or `-` for stdin. When given, it must not be empty. |

Answers the new ticket, as `ticket show` does.

### ticket set

Changes one ticket's fields in one write. Any flag you leave out leaves its field as it is.

```
tandem-cli ticket set --id <id> [--title <string>] [--status <value>] [--assignee <name|self>]
                      [--description <string|->] [--append-description <string|->]
```

| Flag | Meaning |
| --- | --- |
| `--title` | A new title. An empty title is refused. |
| `--status` | A new status. Setting a done ticket back to another status reopens it and clears `completedAt`. |
| `--assignee` | A name, `self`, or `""` to clear it. |
| `--description` | **Replaces** the whole body. `""` clears it; `-` reads stdin. |
| `--append-description` | Adds text after the body, separated by a blank line, and keeps the rest. `-` reads stdin. An empty addition is refused. |

`--description` and `--append-description` together are refused. Answers the ticket.

### ticket move

Moves a ticket to another label in its own project, or to another position in its label. The ref never changes.

```
tandem-cli ticket move --id <id> [--label <name>] [--index <number>]
```

| Flag | Default | Meaning |
| --- | --- | --- |
| `--label` | no label | The label to move the ticket to: a label of the ticket's own project. A label of another project is refused, and so is `""`. |
| `--index` | the end | The 0-based position inside the label. |

Answers the ticket.

> **Warning:** leaving out `--label` moves the ticket to **no label**, even when you only mean to reorder it. To change a ticket's position inside its label, name that label too: `tandem-cli ticket move --id TAN-42 --label frontend --index 0`. The `ticket_move` MCP tool behaves the same way when `label` is left out. This is a known issue and will change in a later release, so that leaving out the label keeps the current one.

### ticket block, ticket unblock

Records that a ticket waits on another, or stops waiting. See [blocks](concepts.md#blocks).

```
tandem-cli ticket block --id <id> --on <id>
tandem-cli ticket unblock --id <id> [--on <id>]
```

`--id` is the ticket that waits, and `--on` the ticket it waits on. `block` is refused, writing nothing, when the edge would point at the ticket itself, close a cycle, or wait on a ticket that is already done or archived. `unblock` with `--on` removes that one edge; without it, every edge the ticket waits on. Removing an edge that does not exist succeeds and changes nothing. Both answer the waiting ticket.

### ticket complete

Moves a ticket to `done`. Running it on a done ticket succeeds and changes nothing.

```
tandem-cli ticket complete --id <id>
```

### ticket archive

Archives one ticket, or every done ticket at once.

```
tandem-cli ticket archive [--id <id>]
```

With `--id`, answers that ticket. Without it, archives every done ticket and answers `{"archived": <count>}`. See [archive](concepts.md#archive).

### ticket comment add, ticket comment list

Adds a comment to a ticket's log, or lists the log in the order it was written.

```
tandem-cli ticket comment add --id <id> --body <string|-> [--author <name>]
tandem-cli ticket comment list --id <id>
```

`--body -` reads the comment from stdin. `--author` defaults to the run's actor (`TANDEM_AGENT` locally, the member or `X-Tandem-Agent` name through a server), and is empty when there is none. `add` answers the comment, `{"at", "author", "body"}`; `list` answers `{"comments": [...]}`.

## Projects

```
tandem-cli project list
tandem-cli project add --name <name> [--abbr <key>]
tandem-cli project rename --from <name> --to <name> [--abbr <key>]
tandem-cli project delete --name <name>
```

| Verb | Notes |
| --- | --- |
| `project list` | Every project with its key and its labels, in board order. Answers `{"projects": [{"name", "key", "labels"}]}`. |
| `project add` | A new, empty project. `--abbr` is its key: upper-case letters and digits, unique across projects. Default: the first three letters of the name (`Tandem` becomes `TAN`). Also creates the notes folder `projects/<name>/`; an existing folder that matches ignoring case is reused. A name that differs from an existing project only in case is refused. |
| `project rename` | Renames a project. Its labels, tickets and refs move with it. `--abbr` changes the key, and is refused once the project has filed a ticket. Also moves the notes folder `projects/<old>/` to `projects/<new>/` and rewrites every `[[project:Old]]` link, keeping its fragment and alias. |
| `project delete` | Deletes an empty project. A project that still holds labels or tickets is refused, and the refusal names them. Its notes folder and notes are left alone; `note links` lists the folder as unmatched. |

Each write answers the project list. The board write commits first and the notes follow: when a folder could not be made or moved, or a link not rewritten (a name that is not one path component, a target folder that already exists, a lock), the answer carries a `note` naming what was left, and `note links` shows the leftovers as `missingFolders`, `unmatchedFolders` and broken typed links. The write itself stands.

## Labels

```
tandem-cli label list
tandem-cli label add --name <name> --project <name>
tandem-cli label rename --from <name> --to <name> [--project <name>]
tandem-cli label delete --name <name>
tandem-cli label move --name <name> [--index <number>]
```

| Verb | Notes |
| --- | --- |
| `label list` | Every label, empty ones included, in board order. Answers `{"labels": [...]}`. |
| `label add` | A new label in a project. `--project` is required. A name that is already a label, or differs from one only in case, is refused. |
| `label rename` | Renames a label; its tickets move with it. `--project` moves the label to another project, and is refused while the label holds any ticket. |
| `label delete` | Deletes a label. Its tickets lose the label and stay in their project with their refs. |
| `label move` | Moves a label to a 0-based position in the list; leaving out `--index` moves it to the end. |

Each write answers the label list. `label delete` also answers `moved`, the number of tickets that lost the label.

## Notes

These verbs act on the [notes](concepts.md#notes). Agents read and write individual notes through the `note_*` [MCP tools](mcp.md); there is no CLI verb that prints or writes a note's text, because the notes are plain files you can open directly.

```
tandem-cli note rename --from <path> --to <path>
tandem-cli note stats [--project <name>]
tandem-cli note links
```

| Verb | Notes |
| --- | --- |
| `note rename` | Renames or moves a note, rewriting every wikilink that points at it. Paths are relative to the notes root. Local only. |
| `note stats` | The notes-health readout, for every project or for one with `--project`. Answers `{"notes", "projects", "totals"}`; the old `bikeshed` field holds the same value as `notes` for one more release, with a warning on stderr. Local only. |
| `note links` | Checks the links between notes. Answers `{"broken", "orphans", "counts"}`. |

## doctor

Checks that the install and the home are healthy. It only reads.

```
tandem-cli doctor
```

Answers `{"ok", "checks": [{"name", "ok", "detail"}]}`, one check each for the home, the store, its integrity, the references between rows, disk space, the binary and schema versions, and the notes (`notes`). It exits `1` when any check fails, and the failing check's `detail` says what to do.

A home an older release left, with its notes still in `bikeshed/`, is reported in the `notes` row: green with a note that the next run moves the folder, or red when both folders hold notes (merge them into `notes/` and remove `bikeshed/`). `doctor` never moves anything itself. For one release the report also carries a `bikeshed` row, the deprecated name of `notes`, and `doctor` prints one warning on stderr: see [versions and compatibility](versioning.md#deprecated-now).

## export and import

These two are for the person who owns the home, not for agents: they have no MCP tool and no remote form.

```
tandem-cli export --out <path|->
tandem-cli import <path|-> [--max-bytes <n>]
```

`export` writes the home (the store and `notes/`) into one `.tar.gz`, readable only by you (mode `0600`). It refuses a path that exists rather than overwrite it; `--out -` writes to stdout. It needs no running server and is safe to run beside one. It prints the path and the size, and one record line (who, when, `door=cli`) on stderr.

`import` restores an archive into an **empty** home: a home that already holds a store, a backup or notes (under `notes/` or the older `bikeshed/`) is refused, with no merge and no force. `-` reads stdin, and `--max-bytes` caps the unpacked size. Nothing is written until every check passes. Stop `tandem serve` on that home first, and pass `--home <empty dir>` to restore somewhere new.

The archive is not encrypted and carries no sign-in session and no token. The board offers the same archive as a download (Export workspace in the menu, or `GET /export`). See [moving and restoring a home](store.md#moving-and-restoring-a-home).

## owner-link

For the person who runs the server, not for agents: no MCP tool and no remote form.

```
tandem-cli owner-link [--origin <url>]
```

Run it on the machine that holds the home. It mints a one-time link that signs one browser in as the workspace owner, the same session the owner token opens, and prints it on stdout:

```
<origin>/login/owner#<code>
```

The origin is `--origin`, else `TANDEM_PUBLIC_ORIGIN`, else the bare path `/login/owner#<code>` with a stderr line saying to put the board's https address in front. A second stderr line says the link works once and expires in 10 minutes. A new link cancels the one before it, so one is live at a time. It exits 0, or 1 when the store cannot be written, and it refuses by name when `TANDEM_SERVER` is set, like `export`. It opens the home directly and runs beside a live `tandem serve`.

The code is in the URL fragment, which a browser never sends, so it reaches no proxy or server log; the page's button posts it. Only a token-mode `tandem serve` answers `/login/owner`. The store keeps the code's SHA-256 digest only, and the access record shows `owner link issued` and `owner link used`, with no code. See [ADR 0058](adr/0058-single-sign-on-and-the-owner-link.md) and [self-hosting](self-hosting.md#recovery).

## update

For the person who installed the binary, not for agents: no MCP tool and no remote form. macOS, Linux and Windows x86_64; there is no release archive for Windows on ARM.

```
tandem-cli update [--check] [--version <x.y.z>] [--force]
```

`update` replaces the running binary with the newest release. It finds the newest tag by following `<base>/latest` to its `/tag/vX.Y.Z` redirect, the way `install.sh` does (never the GitHub API), where `<base>` is `TANDEM_BASE_URL`, else `https://github.com/gianniacquisto/tandem/releases`. It then downloads this platform's `tandem-<version>-<os>-<arch>.tar.gz` (on Windows `tandem-<version>-windows-x86_64.zip`) and `SHA256SUMS`, checks the archive against its own line in the manifest, takes only the `tandem` member (`tandem.exe` in the zip), writes it to a temp file beside the binary, and runs it with `--version`; it puts the file in place only when it answers the expected release. Any failure before that removes the temp file and leaves the old binary as it was. The binary it replaces is the file the `tandem-cli` link points at, so either name updates both.

On macOS and Linux the last step is one atomic rename over the binary. Windows will not overwrite a running `.exe` but will rename it, so there the old `tandem.exe` is renamed to `tandem.exe.<nonce>.old` (a fresh 16-digit hex nonce each time) and the new file is renamed to `tandem.exe`; a running `tandem serve` keeps running from the renamed file, so `update` does not refuse while one runs, and the serve and the board keep answering until you restart it. If the second rename fails, the old file is renamed back and the error says so; if that fails too, the error names the path where the old binary is. The smoke test and the renames wait out a brief sharing violation, since a virus scanner can hold a fresh file. `update` never edits the user PATH, because the binary stays where it is.

The `.old` file stays in the install folder, because a running process still holds it. The next `tandem update` that is not `--check` deletes the leftovers first, before it looks anything up and also when the release is already current: it removes only regular files in the binary's own folder named `<binary name>.<16 lowercase hex>.old`, ignores a failure to delete one a process still holds, and prints nothing about it.

- **Already current**: prints `{"from":"X","to":"X","updated":false}` and `tandem is already up to date (vX)` on stderr, and exits `0`.
- **Updated**: prints `{"from":"X","to":"Y","updated":true}`, then `Updated tandem from X to Y` on stderr, with a reminder that a running `tandem serve` keeps the old binary until you restart it, and that the store migrates on the next command that opens it.
- **`--version <x.y.z>`** (a leading `v` is accepted) installs that release instead of the newest. A version older than the running one is refused unless `--force` is given, because a store the newer release already migrated is then refused by the older binary and needs [the backup](store.md#the-backup); with `--force` the same warning goes to stderr.
- **`--force`** also reinstalls the running release.
- **`--check`** downloads and writes nothing. It prints `{"current":"X","latest":"Y","updateAvailable":true|false}` and exits `0` either way; a failed lookup exits `1`. It works on any build, a build from source included.

It refuses with exit `1` and one stderr line saying what to run instead when: the binary was built from source (no release stamp; rebuild, or install a release with `install.sh`, or `install.ps1` on Windows), the binary's directory is not writable (run the installer with `--reinstall` and that `--bin-dir`; on Windows `install.ps1 -Reinstall -InstallDir "<dir>"`), `TANDEM_SERVER` is set (it acts on this machine's binary only), or the platform has no release archive (releases cover macOS arm64 and x86_64, Linux x86_64 and arm64, and Windows x86_64). Paths in these lines print without the `\\?\` prefix Windows adds. A failed lookup or download, a missing or malformed digest line, a checksum mismatch, an archive without exactly one regular `tandem` (`tandem.exe`) member, with an unsafe member path (absolute, `..`, a drive, a backslash), or with an encrypted or unreadable entry, and a failed smoke test also exit `1`. A malformed `--version` or an unknown flag exits `2`.

### The new-version notice

A release-built `tandem-cli` tells you when a newer release exists, with one stderr line after a verb's own output:

```
tandem 3.2.0 is available (you have 3.1.0). Run: tandem update
```

The answer is cached in `<home>/update-check.json` (`{"checkedAt", "latest"}`), which is not part of the store and not in an `export` archive. When the cache is missing or more than a day old, the run starts a background copy of `tandem` that asks `<base>/latest` once, with a 5 second timeout, and writes the cache; the command itself never waits on it, and any failure is silent. A failed lookup is stamped in the cache too, keeping the last `latest` it knew (or none), so an offline machine also tries once a day rather than on every run. The line is drawn from the cache as it was when the run started, so a release found by that check shows from the next run. So Tandem contacts github.com at most once a day, and only from a terminal.

The notice and its check never run when stderr is not a terminal, when `CI` is set, when `TANDEM_NO_UPDATE_CHECK` is set to any non-empty value, on a build from source, or for `serve`, `update`, `import`, `--help` and `--version`. The `/mcp` endpoint never checks. The check never creates a home: with no home directory it writes no cache. Turn it off with `TANDEM_NO_UPDATE_CHECK=1`.

The board shows the same line as a notice in its header, to the owner and to admins (see [self-hosting](self-hosting.md#updates)). `tandem serve` keeps the same cache fresh with its own background check, at most once a day, and draws the notice from it on each full page load, so a check made by either door reaches the other. The serve's check runs only on a release build and never with `TANDEM_NO_UPDATE_CHECK` set; the notice reads a cache someone else wrote on any build, comparing a build from source by its crate version.

## serve

Starts the board and the MCP endpoint. Its flags, environment variables and start-up checks are in [configuration](configuration.md#tandem-serve).

```
tandem serve [--host <ip>] [--port <port>] [--open] [--public-origin <origin>] [--allow-unauthenticated]
```

## Remote target

Set `TANDEM_SERVER` to the URL of a running `tandem serve`, and every verb runs against that server instead of the local store. Each verb becomes one MCP call to `<url>/mcp`, with the same stdout and the same exit codes as a local run.

```sh
export TANDEM_SERVER=https://board.example.com
export TANDEM_TOKEN=tdm_...   # a personal token, or the owner token
tandem-cli ticket list --status ready
```

- `TANDEM_TOKEN` is sent as `Authorization: Bearer`. The CLI refuses to send it over plain `http://` to a host that is not loopback, and never prints it.
- `TANDEM_AGENT` is sent as the `X-Tandem-Agent` header, so writes record the same actor as a local run.
- `--home` is ignored: the server's home is the one used.
- `serve`, `export`, `import`, `owner-link`, `update`, `note rename` and `note stats` have no remote form and refuse, naming themselves.

## Background

[ADR 0047](adr/0047-serve-is-the-single-door.md) (one server for every session), [ADR 0050](adr/0050-the-home-leaves-and-arrives-as-one-archive.md) (export and import), [ADR 0053](adr/0053-one-prefix-per-project.md) (projects and refs), [ADR 0030](adr/0030-one-entity-the-ticket.md) (the ticket). What may change between releases: [versions and compatibility](versioning.md).
