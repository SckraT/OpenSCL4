# Working on an OpenSCL4 ticket

## Establish scope

1. Read the user request, [tracker rules](issue-tracker.md), issue, decisions and relevant review comments. Confirm the target PR, backend, dependencies and acceptance criteria. For a PR correction, keep its existing head branch and base.
2. Record repository, base SHA, starting head SHA, worktree status and owners of shared files. Use the instructions and checks present in the assigned checkout. Resolve conflicting requirements before changing the affected contract.
3. Identify the smallest reproducible scenario and the evidence required at each [test boundary](testing-standards.md). Separate product work, virtual acceptance, physical acceptance, activation and removal.

## Parallel work

- Start independent tickets together. A dependent implementation waits for a verified prerequisite SHA or a stable agreed interface. A ready label alone does not establish that its dependencies are satisfied.
- Give each writer an isolated worktree and a bounded task. Assign one owner for each shared contract, generated binding input, common matrix and integration branch. Serialize overlapping edits. Use platform workspace conventions for new checkouts.
- Each worker returns its base, head, changes, exact test results, assumptions and unresolved issues. Preserve uncommitted changes and other agents' worktrees. Never reset, clean or rewrite another branch to resolve a conflict.
- Before combining work, check whether the intended commits are already ancestors. Resolve shared behavior once, check both sides' regressions and rerun affected checks on the combined head. Local integration does not grant permission to merge a GitHub PR.

## Review and corrections

1. Use `tdd` for behavior changes. For a defect, reproduce it first. Keep the failing assertion specific enough to distinguish the wrong behavior.
2. Run [applicable checks](../../.agents/skills/openscl4-checks/SKILL.md) and review the complete diff against the pinned base. Use [code-review](../../.agents/skills/code-review/SKILL.md). Keep Standards and Spec independent. For protocol, session or concurrent UI changes, include an adversarial pass over event ordering and failures.
3. Use a reviewer other than the author for independent review. If only self-review is available, label it and leave independent review pending. Record scenario, file and line, impact and missing test for each actionable defect.
4. Address confirmed findings, rerun affected tests and review the resulting diff again. Repeat until no confirmed P1/P2 remain or explicitly report the blocker. Track unresolved P3 findings and reasons. A fix to shared behavior requires another integrated review.
5. For [shared behavior](testing-standards.md#shared-contracts), compare existing test expectations and affected callers with the agreed scope. If a fix requires a broader public contract, surface that decision before changing unrelated behavior.
6. On a new head, distinguish evidence rerun there from evidence inherited from earlier revisions. Check the actual CI jobs, skipped steps and SHA. A green parent or child branch cannot certify a different integration commit.

## Handoff

Use [the PR template](../../.agents/skills/pr/SKILL.md). Default to one draft per ticket with `Refs #NUMBER`. For an assigned correction, update the existing PR. Keep pending acceptance visible. Follow [issue completion rules](issue-tracker.md#completing-implementation-tickets).

Report base and head, changed contracts, evidence per criterion, regression before/after, commands, CI links, remaining risks and untested environments. Record each review round's SHA, findings and verified fixes. Label evidence as rerun on this head, inherited from a named revision with a reason, or pending. Record the test environment separately. Keep local checkout paths and unsanitized test output private. If the remote head moved, reconcile and retest before publication. Use a normal fast-forward push.

DSH hands off to Codex for final review. Unless explicitly authorized, leave PR readiness, merge, issue closure, default activation and release to the owner or designated coordinator.
