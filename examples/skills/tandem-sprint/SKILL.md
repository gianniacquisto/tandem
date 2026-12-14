---
name: tandem-sprint
description: "Run a sprint: draw a batch of ready tickets, build each through the builder, gate each through the reviewer, and close with every batch ticket in a known exit state. Reach for it when the user says run a sprint, asks what the workflow is, or starts a coding pass on this board; and for drain mode when the user says drain the board, work through every ready ticket, or wants the session to run unattended."
---

# Tandem sprint

A sprint is one invocation that takes a batch of `ready` tickets to an exit state: **scope → plan → build → gate → close**. It is a procedure, not a stored entity: the board's statuses, assignees and comment logs are its record. Shaping is the standalone refine pass (`skills/tandem-refine/`), learning is the standalone `retro`; a sprint neither runs nor prompts them.

The sprint's runner is the `sprint` role. It dispatches the `builder` (`agents/builder.md`) and the `reviewer` (`agents/reviewer.md`) and writes no code itself.

## 1. Scope

A sprint covers **one project**: the basename of the directory the pass runs in, with a `-wt-<slug>` worktree suffix stripped, matched case-insensitively against `project_list`. A project the human names overrides it. Use the project's stored spelling from then on. No match: ask the human, because adding a project is the human's call.

Read the board in one round: `ticket_list` with `project` for the project's open tickets, and `ticket_list` with `assignee` human. Another project's ticket belongs to that project's sprint.

## 2. Plan the batch

**Recover first.** A **dead claim** is an `in-progress` ticket whose pass has ended: its log shows no live handoff and no green PR. For each one:

1. Comment with the evidence that the pass has ended.
2. Set it to `ready` with the owner cleared.

From then on it is a ready ticket like any other. If the dead pass left an open PR, the next build reuses that PR (`agents/builder.md`, step 2) rather than opening another.

**Draw `ready` only**, at most five, in stored order:

- skip any row whose `blocked` is true, whatever its status (the edge is the block), with one line naming the blocker;
- report `backlog` rows as `<ref> <title>: <gist>, needs a refine pass`, never drawn: only refine moves a ticket to `ready` (ticket naming follows the Naming tickets rule in `AGENTS.md`);
- leave `on-hold` alone: it is parked on purpose;
- a ticket with an open question, a pending human decision, or more than one pass of work is not ready: report it for refine.

**Order the batch.** A ticket another batch ticket blocks on goes first. Then run the **overlap read** on every batch: read each brief's `## What` for the files it names, and group the batch into tickets that can build side by side and tickets that wait for another because they share a file. Two tickets that touch the same files never build side by side. A brief that names no files counts as overlapping every other ticket and builds alone.

**State the batch before the first dispatch**, in one message to the human: the drawn tickets in order, the skipped ones with their reason, and one question: **one at a time** or **in parallel**. Offer first the recommendation from the overlap read, naming the tickets that run side by side and, for each one that waits, the ticket and file it waits on (for example "TAN-859 and TAN-860 side by side, TAN-862 after TAN-860: both touch `rust/core/src/x.rs`"). Recommend parallel when at least two drawn tickets are disjoint, otherwise one at a time. Ask every sprint and store no answer. When the human named the mode on starting the sprint ("sprint, parallel"), skip the question and state the mode. Wait for the answer before the first dispatch. Zero drawn is a triage-only sprint: report it and stop.

## Model routing

Every dispatch names its model and effort; a subagent never inherits the session's model. The brief's `Size:` line (written by the refiner) picks them. A drawn ticket with no `Size:` takes the size from its latest `scout` comment, or, with none, gets a `scout` (`agents/scout.md`, on `sonnet`, low effort) before its build; the scout's size stands. The `scribe` (`agents/scribe.md`) also runs on `sonnet`, low effort. The session running the sprint only follows this table, so it can run on any model, `haiku` included.

| Size | The ticket | Builder | Reviewer |
| --- | --- | --- | --- |
| `S` | mechanical: a few lines in one area, prose, config, an existing test extended | `haiku`, low | `sonnet`, low |
| `M` | one area, new behaviour, new tests | `sonnet`, low | `sonnet`, medium |
| `L` | crosses layers, touches the schema or a published contract, or many files | `sonnet`, medium | `sonnet`, medium |

**Effort is paid per turn.**

- A **builder** takes many turns, and its tests are its check, so it runs low and earns medium only on an `L` ticket.
- A **reviewer** takes few turns, and judgement is its whole job, so it runs medium on every size past `S`.
- The reviewer runs on `sonnet` or stronger, because the gate is where a cheap read costs most.
- Effort tops out at medium. A pass that needs more gets a stronger model instead.

**Escalate the model, never start high.** The first fix pass runs on `sonnet`, medium. The second, the last before the human, runs on `opus`, medium: the hard bug the cheaper passes could not close is where it earns its cost. No build starts on `opus`. A reviewer that answers `blocked` with `needs a stronger read` is re-dispatched once on `opus`, medium; a second such answer escalates to the human.

On a host whose dispatch takes no model, the agent's own configuration decides, and the routing is advice to the human configuring it.

## 3. Build

One at a time: take the tickets in batch order. In parallel: claim and dispatch every ticket whose files are disjoint from all running builds, up to the whole batch, and when a build hands off, start the next waiting ticket whose files are now free (§2's overlap read). Each builder works in its own worktree. Per ticket:

1. **Claim**: `ticket_set` with `status` in-progress and `assignee` builder.
2. **Dispatch** the `builder`, on the model and effort the routing picks, with the ticket id, its description (`ticket_show`) and its comment log (`ticket_comment_list`). The builder hands to `in-review` only on a green head.
3. **Check the handoff.** Re-read the ticket: `in-review` with a PR number in the log is a build. Anything else is a failed dispatch: remove its worktree, then one fresh dispatch. A second failure makes it a dead claim (§2) with the failure quoted, and the ticket slips.

## 4. Gate

Dispatch the `reviewer`, on the model the routing picks, with the ticket id and the PR. In parallel mode, gate each ticket as its build hands off, without waiting for the others; merge order is first green, first merged. It answers one `VERDICT:` line:

- **`merged`**: the reviewer completed the ticket. Every other open batch PR is now behind `main` and its next gate will say so.
- **`escalated`**: accept it only after `ticket_show` reads status `in-review` and assignee `human`. Anything else is a failed gate: re-dispatch the reviewer once, then hand it over yourself. An escalated ticket leaves the active batch; the sprint does not wait for the human.
- **`blocked`, behind its base**: the sprint updates the branch itself, and this is not a fix pass.
  1. `gh pr update-branch <n>`, which merges `main` in.
  2. Wait for green on the new head: `gh pr checks <n> --watch`.
  3. Gate again.

  A conflict the update cannot merge goes to a fix pass instead.
- **`blocked` on a red check, or `changes-requested`**: run a **fix pass**, a fresh `builder` dispatch on the routing's fix-pass model. Hand it four things and nothing else: the ticket id, the PR number, the head sha the gate read, and the finding quoted. Then gate again. A re-gate may resume its own reviewer session.

**The fix loop has a ceiling: two fix passes per ticket.** A third failing verdict escalates in two writes: a comment quoting the three findings, then `ticket_set` with `status` in-review and `assignee` human. A branch update or a capacity-cancelled CI rerun (`agents/builder.md`, **Wait for green**) does not count toward the ceiling.

## 5. Close

The close runs when every batch ticket has an exit state. There are four, and every batch ticket ends in exactly one:

| Exit | The board reads | Who acts next |
| --- | --- | --- |
| **landed** | `done`, merge commit in the log | nobody |
| **escalated** | `in-review`, assignee `human`, the risk on the PR | the human |
| **slipped** | `ready`, owner cleared, a comment saying why | the next sprint |
| **parked** | `on-hold`, a `## Blocked on` section or the open question at the top | whoever the hold names |

Settle the project as well: a dead claim outside the batch goes back to `ready` with a comment; `human` stays only where a question is open. One comment per ticket the close moves, signed `sprint`, carrying what landed, the outcome and next status, and any issues; none where nothing moved.

As each batch ticket reaches its exit state (the drain's per-ticket loop included), dispatch a scribe for it as `skills/tandem-scribe/` says, and wait for the outstanding ones before the report.

**The close report**, the last thing the sprint says:

```
SPRINT: <project>: <n> landed, <n> escalated, <n> slipped, <n> parked
```

Then one line per batch ticket (`<ref> <title>: landed, PR #<n>`), one line per skipped ticket with its reason, a `Notes:` block with one `SCRIBE:` line per batch ticket, and what waits on the human. Every ticket named in the report follows the Naming tickets rule in `AGENTS.md`: ref, title and gist. A sprint that ends in the middle (the session dies, the human stops it) leaves dead claims, and the next sprint's §2 recovers them.

## Drain mode

**Drain** is the sprint with no cap and no human in the loop: it builds and gates `ready` tickets until none is left, for a session left to run on its own (spending the rest of a usage allowance, say). The human starts it by asking to drain the board, or with "sprint, drain". Every rule above holds except these:

- **No batch, no cap.** Run parallel with no question, up to five builds at once (the sprint's batch size, since a drain has no batch). Draw only tickets whose files are disjoint from every running build (§2's overlap read); the rest wait. A ticket that names no files runs only when nothing else is running. When any ticket reaches an exit state, re-read the board and fill the free slot with the next `ready`, unblocked, untried ticket that overlaps no running build: a merge can unblock a ticket that was blocked at the start.
- **Never wait on the human.** Skip §2's statement of the batch and its question, and start. Anything that needs the human is escalated or parked as §4 and §5 already say, and the drain moves on.
- **One attempt per ticket per drain.** A ticket that slipped or was escalated in this drain is not drawn again in it, so a ticket that keeps failing cannot loop.
- **The circuit breaker.** Three consecutive exits, in the order they happen, that are anything but landed point at something wider than one ticket (CI down, `main` red, the builder misconfigured). Stop drawing, let in-flight tickets reach an exit state or recover them as dead claims, and close.
- **Stop on empty**: no `ready`, unblocked ticket left that this drain has not tried. Then the close (§5) over every ticket the drain carried, with `DRAIN:` in place of `SPRINT:`.

A drain that runs out of usage dies mid-ticket like any interrupted sprint: the next sprint or drain recovers the dead claim in §2. Keep the drain's own window small: read each builder and reviewer report for its one result line, and do not carry their detail forward.

## Release

**A sprint cuts no release.** A release cuts only on the human's explicit words naming the version, and the sprint never prompts for one. When asked, follow the release procedure the repo's `AGENTS.md` names, every step of it, from the landed `main` head.

A patch release the repo cuts automatically, such as one for a Dependabot update, happens outside the sprint and needs nothing from it. A manual minor release tags `main`'s head.
