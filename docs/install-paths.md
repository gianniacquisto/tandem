# Installing Tandem

Tandem ships as one binary per platform. This page covers installing, upgrading (with `tandem update` or the installer), pinning or rolling back a version, uninstalling, and verifying what you downloaded.

A release publishes five archives, `install.sh`, `install.ps1` and one `SHA256SUMS`:

| asset | for | verified by |
| --- | --- | --- |
| `tandem-<version>-darwin-arm64.tar.gz` | macOS on Apple silicon | a line in `SHA256SUMS` |
| `tandem-<version>-darwin-x86_64.tar.gz` | macOS on Intel (cross-built) | a line in `SHA256SUMS` |
| `tandem-<version>-linux-x86_64.tar.gz` | Linux on x86_64, static musl | a line in `SHA256SUMS` |
| `tandem-<version>-linux-arm64.tar.gz` | Linux on arm64, static musl | a line in `SHA256SUMS` |
| `tandem-<version>-windows-x86_64.zip` | Windows on x86_64 | a line in `SHA256SUMS` |
| `install.sh` | macOS and Linux, one line | a line in `SHA256SUMS`, and `DEFAULT_VERSION` stamped to the tag |
| `install.ps1` | Windows, one line | a line in `SHA256SUMS`, and `$DefaultVersion` stamped to the tag |
| `SHA256SUMS` | the manifest | the Release workflow's `stage` job runs the digest check over `dist` before publishing |

## The one-liner

```sh
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh
```

The script asks GitHub for the newest tag, downloads this machine's archive, and verifies its SHA-256 line from the release's own `SHA256SUMS` before it writes anything. A mismatch, a missing line, or a platform with no archive refuses with exit `1` and leaves the install directory untouched.

It installs `tandem` into `~/.local/bin` and links `tandem-cli` to it, so both names reach the same binary. The destination moves with `TANDEM_INSTALL_DIR` or `--bin-dir <dir>`.

## Upgrade with `tandem update`

An installed `tandem` updates itself on macOS, Linux and Windows x86_64:

```sh
tandem update                    # replace tandem with the newest release
tandem update --check            # only report whether a newer release exists
tandem update --version 2.4.0    # a specific release; an older one needs --force
```

It makes the same checks as the installer: this machine's archive, its own line in the release's `SHA256SUMS`, only the `tandem` member (`tandem.exe` from the Windows zip), and a `--version` smoke test of the new binary before it is put in place. Any failure leaves the old binary in place. It refuses, saying what to run instead, for a build from source or a binary in a directory it cannot write. The details, answers and exit codes are in the [CLI reference](cli.md#update). The installer's `--reinstall` below still works and does the same job. On Windows, `update` works while `tandem serve` runs: see [Windows](#windows) for the rename it uses.

A release-built `tandem-cli` also prints one line on stderr when a newer release exists, and the board shows the same line in its header to the owner and admins. To know that, Tandem contacts github.com at most once a day, in the background: from the CLI only when the command runs in a terminal, and from a release-built `tandem serve` in one background thread, never on a request and never from `/mcp`. The two share one cache, so one check serves both. Set `TANDEM_NO_UPDATE_CHECK=1` to turn the checks, the line and the board notice off ([the notice](cli.md#the-new-version-notice)).

## Install, upgrade, reinstall, uninstall

The script has three modes. Each one only ever touches `tandem` and the `tandem-cli` link in the install directory, never `~/.tandem`.

| you want | run | what happens |
| --- | --- | --- |
| first install | the one-liner above | installs the newest release; exits `0` |
| upgrade, or repair a broken binary | `tandem update`, or the one-liner with `--reinstall` | replaces `tandem` with the newest release |
| a specific version, including a downgrade | `--reinstall --version <x.y.z>` | replaces `tandem` with that tag |
| remove | `--uninstall` | removes `tandem` and the `tandem-cli` link |

**Running the installer again is not an upgrade.** If `tandem` is already in the install directory and `--reinstall` is not named, the script prints `already exists; leaving it alone`, downloads nothing, and exits `0`. That exit code is a success, so a script or a second paste of the one-liner looks like it worked while changing nothing. Run `tandem update`, or name `--reinstall` to replace the binary.

Flags reach the script through `sh -s --` when you pipe it from `curl`:

```sh
# upgrade to the newest release
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh -s -- --reinstall

# pin a version (also how you roll back)
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh -s -- --reinstall --version 2.4.0

# remove the binary and the link
curl -fsSL https://github.com/gianniacquisto/tandem/releases/latest/download/install.sh | sh -s -- --uninstall
```

With the script saved to disk the same flags go straight on it:

```sh
sh install.sh --version 2.4.0           # a specific tag (first install)
sh install.sh --bin-dir "$HOME/bin"     # another destination
sh install.sh --reinstall               # replace an existing tandem
sh install.sh --uninstall               # remove the binary and the link
```

Things to know around an upgrade:

- `--bin-dir` (or `TANDEM_INSTALL_DIR`) must match on every run. The script looks only in that directory, so installing into a second directory leaves the first copy in place, and whichever comes first on PATH wins. `which -a tandem` lists every copy; `tandem --version` names the one you are running.
- A running `tandem serve` keeps the old binary until you stop it and start it again. Restart it after an upgrade, or the board and your agents keep talking to the old build ([upgrading the store](store.md#upgrading)).
- The newer binary migrates the store on the first command that opens the store (`doctor` and `import` never do, and a mistyped command moves nothing), and an older binary then refuses the store. A rollback with `--version` (the installer's, or `tandem update --version <x.y.z> --force`) after that needs the backup, not just the old binary: see [the backup](store.md#the-backup).
- `--uninstall` refuses to remove a `tandem` that does not identify itself as this project's binary, and says so.
- Exit codes: `0` installed, removed, or left alone; `1` a refusal (checksum, platform, write failure, no latest release found); `2` a bad argument; a failed download, such as a version with no release, exits with curl's own nonzero code.

`--uninstall` never touches `~/.tandem`: the store and the notes are the user's data, not the binary's. Delete the folder by hand only if you mean to lose them.

On macOS the script strips `com.apple.quarantine` from the installed binary; an archive unpacked by hand needs `xattr -dr com.apple.quarantine <path>` once.

## Windows

`install.sh` does not run on Windows; `install.ps1` is its twin, for Windows PowerShell 5.1 (stock Windows) and later:

```powershell
irm https://github.com/gianniacquisto/tandem/releases/latest/download/install.ps1 | iex
```

It downloads `tandem-<version>-windows-x86_64.zip` and `SHA256SUMS`, finds the digest line for exactly that zip, compares it with `Get-FileHash -Algorithm SHA256` and extracts `tandem.exe` only after a match; a mismatch exits 1 and installs nothing. The binary goes to `%LOCALAPPDATA%\Programs\tandem` (or `$env:TANDEM_INSTALL_DIR`, or `-InstallDir`), and that folder is added to the **user** PATH only when absent. It never uses elevation or the machine PATH. Open a new shell to pick up the PATH change.

`irm ... | iex` cannot pass arguments, so pin a version with `$env:TANDEM_VERSION = '2.4.0'` first. Save the script to run it with parameters:

```powershell
irm https://github.com/gianniacquisto/tandem/releases/latest/download/install.ps1 -OutFile install.ps1
.\install.ps1 -Version 2.4.0      # a specific tag (first install)
.\install.ps1 -Reinstall          # replace an existing tandem.exe
```

Without `-Reinstall` an existing `tandem.exe` is left alone, as with `install.sh`. `install.ps1 -Reinstall` still works but needs `tandem serve` stopped first, because Windows will not overwrite a running executable.

`tandem update` has no such need. It renames the running `tandem.exe` aside to `tandem.exe.<nonce>.old` in the same folder and moves the new one into its name, so the serve keeps running from the renamed file until you restart it. The `.old` file stays until the next `tandem update` (not `--check`) deletes it; a serve that still holds one only delays that. The user PATH is not touched. A `tandem.exe` from before this support cannot update itself on Windows: run `install.ps1 -Reinstall` once, and `tandem update` works from then on. There is no `-Uninstall` yet: delete the folder and its user PATH entry. The zip can still be extracted by hand and checked against its `SHA256SUMS` line.

## Verify by hand

```sh
curl -fsSLO https://github.com/gianniacquisto/tandem/releases/download/v2.4.0/tandem-2.4.0-darwin-arm64.tar.gz
curl -fsSLO https://github.com/gianniacquisto/tandem/releases/download/v2.4.0/SHA256SUMS
grep 'tandem-2.4.0-darwin-arm64.tar.gz$' SHA256SUMS | shasum -a 256 -c
```

The manifest covers every platform's archive and `install.sh`, so the `grep` narrows it to the file this machine downloaded before `shasum` checks it.

## Verify the build's provenance

`SHA256SUMS` proves the download is whole; it does not say who built it. Each tag's five archives also carry a signed build-provenance attestation, made by the Release workflow with GitHub's `actions/attest-build-provenance`. With the GitHub CLI:

```sh
gh attestation verify tandem-2.4.0-darwin-arm64.tar.gz --repo gianniacquisto/tandem
```

A success names the workflow run and the commit that built the archive; a failure means the file did not come from this repository's release workflow. `install.sh` itself is not signed and does not run this check.
