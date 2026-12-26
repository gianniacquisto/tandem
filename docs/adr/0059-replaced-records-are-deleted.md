# A replaced record is deleted, and its index row stays

> **Status:** In force. Amends [ADR 0056](0056-project-docs-and-notes.md). See [the index](README.md).

Agents read the records in this folder and reason from them. A replaced record left in the tree reads like a live one, so an agent builds on a decision that no longer holds.

## Decision

A record that is fully replaced or retired is deleted, and its index row stays. The rule is the shipped default in [`ADR-FORMAT.md`](../../examples/skills/domain-modeling/ADR-FORMAT.md) ("When a decision changes"), and [the index](README.md) holds what is this repo's own. This record deletes nothing itself: the records already dead are cleared separately.

## Considered options

- **Never rewrite, only mark superseded**: what we did until now. Nothing is lost from the tree, and every dead record stays in the path of a search.
- **Delete with no index row**: the number can be reused, and a citation by number resolves to nothing.
