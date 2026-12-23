# CI

Two workflows run the checks and the release, and [a third](#retries-when-a-job-got-no-runner) retries a job that never got a runner. [`ci.yml`](../.github/workflows/ci.yml) (`CI`) runs on every pull request, on every push to `main`, and weekly for `deny`. A backport PR into `release/X.Y` runs that branch's own copy ([automatic patch releases](releasing.md#automatic-patch-releases)). [`release.yml`](../.github/workflows/release.yml) builds, verifies, attests and publishes the archives; [releasing.md](releasing.md) describes it.

## CI jobs

| Job | Runner | What it runs | Filter | Required |
| --- | --- | --- | --- | --- |
| `changes` | ubuntu | Prints the `code` and `platform` answers and the `e2e` answer from `Scripts/changed-paths.sh` | none | no |
| `deny` | ubuntu | `cargo deny check` (advisories, licences, bans, sources) | none, also weekly | no |
| `fmt` | ubuntu | `cargo fmt --check` | `code` | yes |
| `clippy (<os>)` | ubuntu, windows | `cargo clippy -D warnings` | `code` on Ubuntu, `platform` on Windows | yes, both |
| `test (<os>)` | macos, ubuntu, windows | `cargo test`; on macOS also `cargo clippy -D warnings` | `code` on Ubuntu, `platform` elsewhere | yes, all three |
| `repo-checks` | ubuntu | The retired-path scan, the em-dash check and its test, the installer and stager suite, the dev-script suite, the plugin notice suite | none | yes |
| `contention (windows-latest)` | windows | Four store cases that flaked on this runner, ten times each | `platform` | yes, until the test suite review decides |
| `e2e` | ubuntu | The Playwright browser suite in Chromium, Firefox and WebKit, with the report uploaded | `e2e` | yes |

`release.yml`'s required check, `release`, is unchanged here.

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

Required: `fmt`, `clippy` on Ubuntu and Windows, `test` on all three OSes, `contention (windows-latest)`, `repo-checks`, `e2e` and `release`. `release/*` requires the same checks, through its own rule. `deny` is not required on purpose: a new advisory would turn unrelated pull requests red, so it runs on every pull request and weekly instead. `contention` stays required until the test suite review (TAN-978) decides.

## Retries when a job got no runner

GitHub sometimes has no runner free, mostly for macOS. It gives up on a waiting job after about 15 minutes and the run goes red, although nothing in the change is wrong. [`retry-no-runner.yml`](../.github/workflows/retry-no-runner.yml) re-runs such a job by itself, so wait before re-running it by hand. It runs [`Scripts/retry-no-runner.sh`](../Scripts/retry-no-runner.sh), which holds the rules.

- **What**: failed `CI` and `Release` runs from the last 24 hours, for pull requests, pushes to `main` and tags, where a job never got a runner. A job cancelled by a newer push or by a person is not one of those. Weekly and manual runs are not retried.
- **How often**: a sweep every 10 minutes, or later when GitHub delays its schedules. So an attempt costs GitHub's 15 minutes plus the wait for the next sweep.
- **The cap**: five attempts in all, the first included. After the fifth the run stays red for a person.
- **A mixed run**: when a job got no runner and another job really failed (an open advisory in `deny`, say), only the job without a runner is re-run, one job per sweep. The real failure is never re-run and stays red.
- **Stale runs**: a pull request run is retried only while the PR is open at that head and no newer run exists for it, a tag run only while the tag still names the same commit, and a run on `main` waits until no other run of its workflow on `main` is waiting or in progress.
- **Reading it**: each sweep's step summary has one line per run it re-ran or skipped, with the reason.
- **By hand**: `gh workflow run retry-no-runner.yml` is a dry run that only lists the plan; add `-f dry_run=false` to act.
- **To stop it**: `gh workflow disable retry-no-runner.yml`. GitHub also turns schedules off by itself after 60 days without repository activity; `gh workflow enable retry-no-runner.yml` turns it on again.

## Why `contention` exists

Windows runners flaked on the store's concurrent-writer cases: two writers over one home answered `Locked`, or lost a row. Ten runs in one job are the evidence that the writers' retry and lock window hold, so a failure there is a red gate, not a re-run. (A job that never got a runner is [retried](#retries-when-a-job-got-no-runner): nothing ran.)

## Cache

No CI job caches cargo or `rust/target` (TAN-977): the Windows cache was 3.4 GB, cost about 1.5 minutes to restore and about 10 to save, and saved little compile time. `release.yml` still caches.
