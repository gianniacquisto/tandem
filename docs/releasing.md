# Releasing

One repo, one workflow: a tag's Release run builds and verifies five standalone `tandem` archives, then publishes them with `install.sh` and one `SHA256SUMS`. There is no Homebrew tap, no Electron package and no Node toolchain in the path (CUT-16, [ADR 0046](adr/0046-tandem-serve-and-single-binary-distribution.md)).

A release cuts only on the human's explicit words naming the version, with one exception: a green Dependabot cargo merge on `main` cuts the next patch with no human act ([automatic patch releases](#automatic-patch-releases)). Otherwise a batch close cuts no release by default and never prompts for one. The manual acts below live in [`examples/skills/tandem-sprint/SKILL.md`](../examples/skills/tandem-sprint/SKILL.md) under Release as the same steps, run by hand when the human asks.

To cut a release:

1. Tag the trunk: `main`'s head is the release.
   - Tag `main`'s head and push the tag, a lightweight tag, the repo's convention: `git tag v2.5.0 origin/main && git push origin v2.5.0`. There is no release line to move, because `main` takes the merges, so the tag names the commit that is actually on `main` ([ADR 0019](adr/0019-integration-branch.md)).
   - Watch the [Release workflow](https://github.com/gianniacquisto/tandem/blob/main/.github/workflows/release.yml) run for the tag until the GitHub release publishes. A run where a job got no runner is [retried by itself](ci.md#retries-when-a-job-got-no-runner), so wait before re-running it by hand.
   - The Claude Code plugin pin follows by itself: once the release is published, [`pin-plugin.yml`](../.github/workflows/pin-plugin.yml) opens a PR that moves the plugin's `ref` in `.claude-plugin/marketplace.json` to the tag and merges itself. Check that it merged. Only when no such PR appears, pin by hand: `Scripts/pin-plugin.sh 2.5.0` rewrites the `ref` after checking the tag is on origin, and that change lands on `main` through a PR. Claude Code reads the marketplace from `main` and fetches the plugin from the tag, so the order is tag first, pin second: a ref naming a tag not yet pushed breaks every install ([ADR 0051](adr/0051-a-claude-code-plugin-is-the-connector.md)).
2. The Release workflow runs on a `v*` tag and on a manual dispatch, never on a pull request, and is four jobs, all cargo ([the job table](ci.md#release-jobs)). `targets` reads the list of targets, then `build` is a matrix over [`.github/release-targets.json`](../.github/release-targets.json) that builds five archives: darwin-arm64 (`macos-latest`), darwin-x86_64 (cross-built on the same arm64 runner for `x86_64-apple-darwin`; its smoke runs under Rosetta when `arch -x86_64 /usr/bin/true` succeeds, else `--version` only, and the log says which), linux-x86_64 (`x86_64-unknown-linux-musl`), linux-arm64 (`aarch64-unknown-linux-musl` on `ubuntu-24.04-arm`) and windows-x86_64. The Linux builds are static musl and the job fails if `ldd` reports a dynamic executable. Each runs `cargo build --release -p tandem` with `TANDEM_VERSION` set to the version, package the one executable, and smoke-test it: `tandem --version` names the stamp, `tandem serve --port 0` answers `GET /` and `GET /notes` with `200 OK` and the server's `Content-Security-Policy` header, and the server shuts down cleanly. The archives are `tandem-<version>-darwin-arm64.tar.gz`, `-darwin-x86_64.tar.gz`, `-linux-x86_64.tar.gz`, `-linux-arm64.tar.gz` and `tandem-<version>-windows-x86_64.zip`, each carrying the executable, `LICENSE` and `NOTICE.txt` at its root; the packaging step fails when its listing lacks one. The steps of one leg are [`.github/actions/build-archive`](../.github/actions/build-archive/action.yml), which `ci.yml` uses too; the Windows leg also runs the installer and `tandem update` suites against its zip, and the darwin-arm64 leg runs `Scripts/test_install.sh`.
   - `stage` waits for all five. It downloads the archives, runs `Scripts/stage-release-assets.sh <version> dist` to stamp `install.sh` with the tag's version and write one `SHA256SUMS` covering the five archives and the script, verifies the manifest with `sha256sum -c` (or `shasum -a 256 -c`), and on a tag run uploads the staged `dist/` as one artifact for the `publish` job. `stage` holds `contents: read`. A re-push of the same tag re-cuts the release without ever removing it: `gh release create` when absent, else `gh release upload --clobber` and `gh release edit`, so `releases/latest/download/install.sh` never 404s mid-run. A tag-only `publish` job, which needs `stage` and holds `contents: write`, `id-token: write` and `attestations: write` (no other job does), downloads that artifact, re-checks `SHA256SUMS` on what it received, then runs `actions/attest-build-provenance` over the five archives and publishes the GitHub release. `SHA256SUMS` is kept.
   - Pull requests check packaging through CI's `package` job, which builds one Linux archive, or all five when the pull request touches what packaging reads ([targets](ci.md#targets)). Before tagging, run the whole Release workflow without publishing: `gh workflow run release.yml --ref main` builds and smokes all five and `stage` verifies them as version `0.0.0`; `publish` runs on a `v*` tag alone.
3. Users install with the one-liner in [`README.md`](../README.md) (`curl -fsSL .../releases/latest/download/install.sh | sh`), or with the archive for their platform. [`install-paths.md`](install-paths.md) describes what each route asks of the user and how it verifies the download.

**Breaking changes.** A PR that renames or removes an MCP tool, one of its parameters or answer fields, a CLI verb, flag, output field or exit code, an environment variable, or one of the HTTP routes `/health`, `/mcp`, `/events` and `/export`, or changes what one of them means, carries the GitHub label `breaking`. `Scripts/release-notes.sh` lists every such PR first, under "Breaking changes", which is what [versions and compatibility](versioning.md) promises users. A CLI or HTTP removal is deprecated, with a warning, for at least one minor or major release before it lands. Patch releases do not count.

The installer line is a contract in two places: `README.md` and the release-notes lead in `Scripts/release-notes.sh`. Change one and the other moves in the same commit.

## Automatic patch releases

`main` usually holds unreleased work, so an automatic patch never tags `main`'s head. Each minor release has a maintenance branch, `release/X.Y`, that starts at its tag and takes only Dependabot cargo updates, each backported from `main` by a PR. A patch is a tag on that branch.

**Trigger.** [`dependabot-auto-merge.yml`](../.github/workflows/dependabot-auto-merge.yml) enables auto-merge (a merge commit) on a Dependabot PR to `main` when its update type is semver patch or minor, and the required checks decide whether it merges. Once the `CI` workflow ([`ci.yml`](../.github/workflows/ci.yml)) succeeds on a push to `main`, [`patch-backport.yml`](../.github/workflows/patch-backport.yml) looks up the pull request behind the commit, and goes on only when `dependabot[bot]` opened it from a `dependabot/cargo/` branch, every update Dependabot lists in its commit is semver patch or minor, only `Cargo.toml` and `Cargo.lock` files changed, and the merge carries no person's commit (`Scripts/patch-check.sh`). A commit is Dependabot's when `dependabot[bot]` is its author, GitHub's `noreply@github.com` its committer and no one else a co-author; a merge commit counts for nothing when it resolves no conflict and adds no change. This keeps accidents out of a patch and is not a security boundary: a person with push access can forge an author. That holds whoever merged it: a major cargo PR that a person merges is not backported. Runs go one at a time and wait their turn (`queue: max`), so a later push to `main` does not replace a waiting one.

**What it does.**

1. Takes the highest `vX.Y.Z` tag by semver order (`Scripts/next-patch.sh`) and uses its `release/X.Y` branch. The first backport after a minor release creates the branch from that tag, so cutting a release needs no extra step.
2. Cherry-picks that PR's merge commit and nothing else onto `backport/X.Y/pr-N`, with `-x` so the release notes can name the source. When the cherry-pick does not apply, or leaves a lock that does not fit the manifests, it applies the PR's `Cargo.toml` changes and updates `rust/Cargo.lock` for the bumped crates and what they need (`Scripts/patch-apply.sh`).
3. Opens a PR into `release/X.Y` that merges itself once the required checks pass. The checks run the workflow files and scripts of the release branch, so a change to `main`'s CI cannot fail a patch.
4. [`patch-tag.yml`](../.github/workflows/patch-tag.yml) looks at the latest release line every hour and tags a merged backport with the next patch (`Scripts/patch-tag.sh`), and the Release workflow publishes it. GitHub may fire that hourly schedule hours late, so a merged backport can wait that long for its tag. To tag at once: `gh workflow run patch-tag.yml`. [`patch-notes.yml`](../.github/workflows/patch-notes.yml) then rewrites that release's notes with `main`'s `Scripts/release-notes.sh`, because the Release run uses the release branch's older tree.
5. After the release is published, `pin-plugin.yml` opens a `pin-plugin/X.Y.Z` PR that runs `Scripts/pin-plugin.sh X.Y.Z` and merges itself. It does so after every published release, a manual one included, and never moves the pin to a lower version.

Nothing merges back into `main`, which already holds the update. The next minor's notes leave out the PRs a patch already listed.

**What it does not do.**

- A semver-major or unknown update type is not auto-merged, and the `dependabot-auto-merge` run summary says so. A person who merges it gets no patch either: it ships with the next minor or major release.
- A GitHub Actions update, or any merge that is not a Dependabot cargo PR, is not backported.
- A Dependabot PR that carries a person's commit is not backported, even when the update needs it: it ships with the next minor or major release. A clean "Update branch" merge does not count. To ship it sooner, cut `backport/X.Y/pr-N` from `release/X.Y`, run `git cherry-pick -x -m 1 <merge-sha>` there (a squashed or rebased PR takes no `-m 1`), and open a PR into `release/X.Y`: `patch-tag.yml` tags any merged PR from a `backport/` branch of this repo.
- A red `ci.yml` run on `main` backports nothing, until [a retry](ci.md#retries-when-a-job-got-no-runner) turns it green.
- A merge that is already in a tag or on the release branch is skipped, so running it again is safe.
- A backport that merges after a newer minor has shipped cuts no tag, because only the latest release gets patches.

Each of these leaves a line in the run summary.

**What needs a person.** These fail the run, or leave a PR open:

- A backport PR with red checks stays open and cuts nothing: push a fix to its branch, or close it to skip that patch.
- While one backport is open, the next is not opened, because the two together would be untested. Merge or close the first, then run the workflow by hand for the second.
- A change that neither cherry-picks nor rebuilds its lock opens no PR. Neither does one whose rebuilt lock lacks a version the update brought.
- Only a backport's merge is tagged. Another commit merged on top of an untagged backport holds the patch until the next backport, whose tag then ships both.
- A patch tagged by hand on `main` blocks the line until the next minor. Tag it on `release/X.Y` instead.

After a failed run, running it again for the same merge picks up where it stopped. When its push is refused, the line moved in the meantime: delete the `backport/X.Y/pr-N` branch first. A run by hand takes the merge commit, and with `dry_run=true` (the default) it pushes nothing: `gh workflow run patch-backport.yml -f sha=<merge-sha> -f dry_run=true`.

**What a person has to set up.**

- A GitHub App installed on this repository only, with repository permissions Contents: write, Pull requests: write and Workflows: write. A release branch's workflow files differ from `main`'s, and GitHub refuses such a push without the last one. A permission added later takes effect only once the installation accepts it.
- Its two secrets, `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`, in both the Actions secrets and the Dependabot secrets. A run that Dependabot triggers reads only the Dependabot store.
- The repository setting "Allow auto-merge".
- A branch protection rule for `release/*` that requires the same status checks as `main`. Without it a backport PR would merge untested, so `patch-backport.yml` leaves the PR open and fails its run. When a job is added or renamed on `main`, change this rule only after the next minor release: the current release branch still reports the old names. A check that `main` dropped altogether comes off this rule at once: a required name that a branch's workflows no longer report blocks its backports, and dropping it blocks none. A renamed check is not a dropped one: `release` became `package`, so `release` stays on this rule until the next minor, whose branch reports `package`.

The App does the pushes and merges because a push made with `GITHUB_TOKEN` starts no workflow.

**How to stop it.**

- Disable the workflows: `gh workflow disable dependabot-auto-merge.yml` and `gh workflow disable patch-backport.yml`. Disable `patch-tag.yml` too when a merged backport must not ship. This cancels nothing already in flight: cancel a running run, and turn auto-merge off on an open Dependabot PR with `gh pr merge --disable-auto <number>`. Close an open backport PR, because a later run would set it to merge again.
- Or delete the Dependabot copy of the two App secrets, which stops Dependabot PRs from merging themselves. A patch or minor cargo PR that a person merges is still backported, because that run reads the Actions copy.
- To withdraw the App's access altogether, revoke its private key or uninstall it.

## Supply chain

- **Audit.** The `deny` job in `ci.yml` runs `cargo deny check` (advisories, licences, bans, sources) against `rust/deny.toml` on every PR and push, and weekly on a schedule, so a new advisory against `Cargo.lock` is found without a push. A new unmaintained-crate notice that is only transitive goes into `ignore` in `deny.toml` with a reason; a vulnerability never does without a decision. Run it locally with `cargo install cargo-deny --locked` and `cargo deny check` in `rust/`.
- **Pins.** Every `uses:` in `.github/workflows` names a full commit SHA with the version in a trailing comment (`rust/core/tests/ci_workflows.rs` enforces it). `.github/dependabot.yml` checks daily and opens one PR per ecosystem (`cargo` in `rust`, and `github-actions`) that moves them. A green patch or minor one merges itself and a major one waits for a person; a cargo merge then [cuts a patch release](#automatic-patch-releases).
- **Checkouts** that do not push set `persist-credentials: false`.
