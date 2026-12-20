---
name: implement-spec
description: "Coordinate dependent OpenSCL4 tickets through verified prerequisites and independent review."
disable-model-invocation: true
---

## Plan the work

1. Read the spec, linked GitHub issues, comments and [tracker rules](../../../docs/agents/issue-tracker.md). Map blocking edges, acceptance criteria, shared files and owners. Follow the [agent workflow](../../../docs/agents/agent-workflow.md) throughout.
2. Confirm the delivery plan. Default to one draft per ticket. Use a shared integration branch when the assignment calls for one. When resuming a PR, record its base, published head and any local commits ahead of it. Preserve unpublished work.
3. Start independent tickets in parallel. A dependency is satisfied for implementation by a verified prerequisite commit or an agreed stable interface. Record which one each worker used. Verify the actual combined behavior before claiming integration.

## Implement and integrate

1. Assign each worker a clean worktree, task branch, pinned starting SHA and bounded files. Pass the ticket, acceptance criteria and relevant context by reference. Serialize edits to shared contracts and generated inputs.
2. Workers follow [review and corrections](../../../docs/agents/agent-workflow.md#review-and-corrections) in their assigned worktree. Return the base and head SHAs, tests, changed contracts and unresolved findings to the coordinator. Keep publication with the assigned owner.
3. On an assigned integration branch, one integrator checks ancestry and combines each reviewed change once. Resolve overlapping behavior explicitly and rerun affected checks on the combined head. For separate drafts, record the prerequisite revisions and use an isolated checkout for any combined checks.
4. Re-evaluate the remaining dependencies after each verified result. An open prerequisite PR and an unverified local merge require distinct status in the handoff.

## Review and hand off

Run [code-review](../code-review/SKILL.md) on the complete intended diff, including the combined result for dependent changes. Apply the [correction loop](../../../docs/agents/agent-workflow.md#review-and-corrections) after every confirmed fix. Carry unresolved findings and unverified environments into the report.

Follow the [handoff rules](../../../docs/agents/agent-workflow.md#handoff). For DSH delivery keep drafts with `Refs #NUMBER` for Codex. Local integration grants no authority to mark a PR ready, merge it or close tickets. Preserve other agents' worktrees and any checkout with unpublished changes.
