# CI

Two workflows run the checks and the release, and [a third](#retries-when-a-job-got-no-runner) retries a job that never got a runner. [`ci.yml`](../.github/workflows/ci.yml) (`CI`) runs on every pull request, on every push to `main`, and weekly for `deny`. A backport PR into `release/X.Y` runs that branch's own copy ([automatic patch releases](releasing.md#automatic-patch-releases)). [`release.yml`](../.github/workflows/release.yml) (`Release`) runs on a `v*` tag and on a manual dispatch, and builds, verifies, attests and publishes the archives; [releasing.md](releasing.md) describes it.

## CI jobs

| Job | Runner | What it runs | Filter | Required |
| --- | --- | --- | --- | --- |
| `changes` | ubuntu | Prints the `code`, `platform` and `e2e` answers from `Scripts/changed-paths.sh`, and the `targets` to package | none | no |
| `deny` | ubuntu | `cargo deny check` (advisories, licences, bans, sources) | none, also weekly | no |
| `fmt` | ubuntu | `cargo fmt --check` | `code` | yes |
| `clippy (<os>)` | ubuntu, windows | `cargo clippy -D warnings` | `code` on Ubuntu, `platform` on Windows | yes, both |
| `test (<os>)` | macos, ubuntu, windows | `cargo test`; on macOS also `cargo clippy -D warnings` | `code` on Ubuntu, `platform` elsewhere | yes, all three |
| `repo-checks` | ubuntu | The retired-path scan, the em-dash check and its test, the installer and stager suite, the dev-script suite, the plugin notice suite | none | yes |
| `contention (windows-latest)` | windows | Four store cases that flaked on this runner, ten times each | `platform` | yes, until the test suite review decides |
| `e2e` | ubuntu | The Playwright browser suite in Chromium, Firefox and WebKit, with the report uploaded; the browser install gets three tries of three minutes | `e2e` | yes |
| `build (<target>)` | the target's | The [build-archive action](../.github/actions/build-archive/action.yml): the release archive as version `0.0.0`, smoked, uploaded as `tandem-<artifact>` | [targets](#targets) | no |
| `package` | ubuntu | Fails unless `build` succeeded, then stages the listed archives with the installers and verifies `SHA256SUMS` | none | yes |

A pull request keeps one run per ref, and a newer push to it cancels the older run. Every other run, each push to `main` included, has a group of its own, so runs on `main` can overlap and each merge keeps its own result. A waiting push run is never replaced, which is what lets the patch workflow act on every cargo merge (TAN-989).

## Release jobs

| Job | Runner | What it does | Permissions |
| --- | --- | --- | --- |
| `targets` | ubuntu | Reads every row of the targets file for the matrix | read |
| `build (<target>)` | the target's | The same build-archive action, for all five, stamped with the tag's version (`0.0.0` on a dispatch) | read |
| `stage` | ubuntu | Fails unless `build` succeeded, checks the five archives, stages `install.sh`, `install.ps1` and `SHA256SUMS`, and on a tag uploads `release-dist` | read |
| `publish` | ubuntu | Tags only: attests the archives and creates or updates the GitHub release | write |

## Targets

[`.github/release-targets.json`](../.github/release-targets.json) is the one list of targets; both workflows build their matrix from it. A pull request builds the `linux-x86_64` row alone, and all five when [`Scripts/touches-paths.sh`](../Scripts/touches-paths.sh) finds a packaging path among its changes. The paths are in the `targets` step of `ci.yml`: the release workflow, the targets file, the two actions, the installers, the stager, the smoke, installer and update test scripts, the lock, the toolchain pin, and any `Cargo.toml` or `build.rs` under `rust/`. A push to `main` and a dispatch of `CI` build Linux alone; a dispatch of `Release` builds all five. A pull request the script cannot judge (no parent, an empty diff, a git failure, a missing script) builds all five.

## Filters

`changes` runs `Scripts/changed-paths.sh` once per filter. On a pull request it diffs the merge commit against its first parent and prints `false` only when every changed file is on that filter's list. Any doubt (a push, no parent, an empty diff, a script that prints nothing) runs the gates, so a filter only skips work it can prove is irrelevant.

- `code` skips when every file is under `Resources/` or is `LICENSE`. It gates the Ubuntu legs. Cargo tests read `docs/`, `examples/`, `GLOSSARY.md`, `NOTICE.txt` and `AGENTS.md` (the doc-drift, ADR, label and notice tests), so a docs-only pull request still runs them, once, on Ubuntu.
- `platform` skips when every file is under `Resources/`, `docs/` or `examples/`, or is one of `LICENSE`, `README.md`, `CONTRIBUTING.md`, `GLOSSARY.md`, `DESIGN.md`, `CLA.md`, `NOTICE.txt` and `AGENTS.md`. It gates the Windows leg of `clippy`, the macOS and Windows legs of `test`, and `contention`. `Fixtures/` is not on it, because tests read it as data.
- `e2e` skips on the `platform` list plus `Fixtures/`.

A skipped leg still reports under its own name. The gate is on the steps and on the setup action's `enabled` input, never on the job, because a required check that a skipped job never reports reads "Expected" forever. When `platform` answers `false`, `test (macos-latest)` also runs on an Ubuntu runner, where its steps skip, so a docs-only pull request takes no macOS runner. Any other answer, an empty one included, takes macOS.

macOS has no `clippy` job: macOS runners are often short, so clippy is a second step of `test (macos-latest)`. It runs after failed tests too, so one run shows both results, and either failure fails the job.

A `push` to `main` ignores `Resources/**` and `LICENSE` through `paths-ignore`.

## Required checks

`main`'s branch protection matches required checks by job name only, and requires no up-to-date branch. Renaming a workflow file or its `name:` breaks nothing. Renaming a job does, and so does a required job that reports nowhere.

Required: `fmt`, `clippy` on Ubuntu and Windows, `test` on all three OSes, `contention (windows-latest)`, `repo-checks`, `e2e` and `package`. `release/*` has its own rule, which follows the job names of the newest release line: a line cut before `package` existed still reports `release` ([what a person sets up](releasing.md#automatic-patch-releases)). `deny` is not required on purpose: a new advisory would turn unrelated pull requests red, so it runs on every pull request and weekly instead. `contention` stays required until the test suite review (TAN-978) decides.

## Retries when a job got no runner

GitHub sometimes has no runner free, mostly for macOS. It gives up on a waiting job after about 15 minutes and the run goes red, although nothing in the change is wrong. [`retry-no-runner.yml`](../.github/workflows/retry-no-runner.yml) re-runs such a job by itself, so wait before re-running it by hand. It runs [`Scripts/retry-no-runner.sh`](../Scripts/retry-no-runner.sh), which holds the rules.

- **What**: failed `CI` and `Release` runs from the last 24 hours, for pull requests (on an older release line `Release` runs there too), pushes to `main` and tags, where a job never got a runner. A job cancelled by a newer push or by a person is not one of those. Weekly and manual runs are not retried.
- **How often**: a sweep starts each time a `CI` or `Release` run finishes red, so an attempt usually costs GitHub's 15 minutes and little more. A green or cancelled run starts a skipped one. Each sweep reads the run list itself and takes nothing from the run that started it.
- **The backup**: a schedule asks for a sweep every 10 minutes, but GitHub may fire it hours late or drop it, so do not count on it. A run that finishes red while nothing else runs is still swept, by the sweep its own end starts.
- **Where a chain stops**: each retry's end starts the next sweep. GitHub says `workflow_run` [cannot chain more than three levels of workflows](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run), and does not say whether a re-run counts as a level. If a chain stops, the next `CI` or `Release` run that finishes red, or the schedule, picks the job up.
- **The cap**: five attempts in all, the first included. After the fifth the run stays red for a person.
- **A mixed run**: when a job got no runner and another job really failed (an open advisory in `deny`, say), only the job without a runner is re-run, one job per sweep. The real failure is never re-run and stays red.
- **Stale runs**: a pull request run is retried only while the PR is open at that head and no newer run exists for it, a tag run only while the tag still names the same commit, and a run on `main` waits until no other run of its workflow on `main` is waiting or in progress.
- **Reading it**: each sweep's step summary has one line per run it re-ran or skipped, with the reason.
- **By hand**: `gh workflow run retry-no-runner.yml` is a dry run that only lists the plan; add `-f dry_run=false` to act.
- **To stop it**: `gh workflow disable retry-no-runner.yml`. GitHub also turns schedules off by itself after 60 days without repository activity; `gh workflow enable retry-no-runner.yml` turns it on again.

## Why `contention` exists

Windows runners flaked on the store's concurrent-writer cases: two writers over one home answered `Locked`, or lost a row. Ten runs in one job are the evidence that the writers' retry and lock window hold, so a failure there is a red gate, not a re-run. (A job that never got a runner is [retried](#retries-when-a-job-got-no-runner): nothing ran.)

## Cache

No job in either workflow caches cargo or `rust/target` (TAN-977): the Windows cache was 3.4 GB, cost about 1.5 minutes to restore and about 10 to save, and saved little compile time. A tag run could restore only from `main`, where `Release` never runs.
