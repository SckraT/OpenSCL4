---
name: code-review
description: "Review a pinned OpenSCL4 diff against standards and the issue in parallel. Challenge failure paths for protocol, session, bridge and concurrent UI changes. Use for PRs, branch reviews and rechecks."
---

Review a pinned diff on two independent axes. For protocol, session, bridge and concurrent UI changes, include the [adversarial pass](#5-adversarial-pass) below.

- **Standards**: does the code conform to this repo's documented coding standards?
- **Spec**: does the code faithfully implement the originating issue / spec?

Both axes run as **parallel sub-agents** so they don't pollute each other's context, then this skill aggregates their findings.

Use the [OpenSCL4 tracker](../../../docs/agents/issue-tracker.md), [review standards](../../../docs/agents/review-standards.md) and [handoff rules](../../../docs/agents/agent-workflow.md).

## Process

### 1. Pin the review range

Use any comparison or refs supplied by the user. For a PR, fill in unspecified endpoints from `gh pr view <number> --repo SckraT/OpenSCL4 --json baseRefName,baseRefOid,headRefOid`. For local review, use `HEAD` as the default head and ask for a base when the request leaves it unspecified.

Resolve the base and head to commit SHAs with `git rev-parse --verify`. If PR commits are missing locally, fetch `refs/heads/<base-name>` and `refs/pull/<number>/head` from `origin` and verify the pinned SHAs. Use `git diff <base-sha>...<head-sha>` for the default merge-base comparison and `git log <base-sha>..<head-sha> --oneline` for the commit list.

Confirm both commits resolve and the diff is non-empty before assigning reviewers. Run local checks in a clean worktree at the pinned head. Record both SHAs and keep the checkout path local. For a stacked PR also check the integrated diff and whether the prerequisite commits are already included.

For a recheck, also inspect the delta since the last reviewed SHA. Report unpublished local fixes separately. Check the remote head again before attributing CI results.

### 2. Identify the spec source

Look for the originating spec, in this order:

1. The user's assignment, explicit decisions and supplied spec, including any scope restrictions.
2. The PR body, linked issues and review comments. Follow `Refs` as well as closing links. Read the acceptance criteria and check which tickets the diff implements.
3. Issue references in the commit messages and matching specs under `docs/`. If no spec can be identified, state that limitation and skip the Spec axis.

### 3. Identify the standards sources

Start with [the client route](../../../docs/architecture/overview.md) and the applicable ADRs. Check the owning guide and tests on the reviewed SHA. Verify that working examples use available packages, commands and flags. Treat [archived reports](../../../docs/history/archive.md) as evidence for their recorded revisions. Check the original SHA before relying on an old capture or comparison.

On top of whatever the repo documents, the Standards axis always carries the **smell baseline** below: a fixed set of Fowler code smells (_Refactoring_, ch.3) that applies even when a repo documents nothing. Two rules bind it:

- **The repo overrides.** A documented repo standard always wins; where it endorses something the baseline would flag, suppress the smell.
- **Always a judgement call.** Each smell is a labelled heuristic ("possible Feature Envy"), never a hard violation. Like any standard here, skip anything tooling already enforces.

Each smell reads _what it is_ → _how to fix_; match it against the diff:

- **Mysterious Name**: a function, variable, or type whose name doesn't reveal what it does or holds. → rename it; if no honest name comes, the design's murky.
- **Duplicated Code**: the same logic shape appears in more than one hunk or file in the change. → extract the shared shape, call it from both.
- **Feature Envy**: a method that reaches into another object's data more than its own. → move the method onto the data it envies.
- **Data Clumps**: the same few fields or params keep travelling together (a type wanting to be born). → bundle them into one type, pass that.
- **Primitive Obsession**: a primitive or string standing in for a domain concept that deserves its own type. → give the concept its own small type.
- **Repeated Switches**: the same `switch`/`if`-cascade on the same type recurs across the change. → replace with polymorphism, or one map both sites share.
- **Shotgun Surgery**: one logical change forces scattered edits across many files in the diff. → gather what changes together into one module.
- **Divergent Change**: one file or module is edited for several unrelated reasons. → split so each module changes for one reason.
- **Speculative Generality**: abstraction, parameters, or hooks added for needs the spec doesn't have. → delete it; inline back until a real need shows.
- **Message Chains**: long `a.b().c().d()` navigation the caller shouldn't depend on. → hide the walk behind one method on the first object.
- **Middle Man**: a class or function that mostly just delegates onward. → cut it, call the real target direct.
- **Refused Bequest**: a subclass or implementer that ignores or overrides most of what it inherits. → drop the inheritance, use composition.

### 4. Spawn both sub-agents in parallel

Issue both sub-agent calls together, in the foreground, and aggregate the reports they return.

**Standards sub-agent prompt** should include:

- Both pinned SHAs, the review worktree, the full diff command and the commit list.
- For shared changes, inspect [changed expectations](../../../docs/agents/testing-standards.md#shared-contracts) against the base SHA. Trace an unaffected operation through its callers even when CI passes.
- The list of standards-source files you found in step 3, **plus the smell baseline from step 3** pasted in full (the sub-agent has no other access to it).
- The brief: "Report, per file/hunk where relevant, (a) every place the diff violates a documented standard: cite the standard (file + the rule); and (b) any baseline smell you spot: name it and quote the hunk. Distinguish hard violations from judgement calls: documented-standard breaches can be hard, but baseline smells are always judgement calls, and a documented repo standard overrides the baseline. Skip anything tooling enforces. Under 400 words."

**Spec sub-agent prompt** should include:

- Both pinned SHAs, the review worktree, the diff command and the commit list.
- The path or fetched contents of the spec. For each changed public outcome, identify which requirement authorizes it. Include affected models and clients outside the ticket.
- The brief: "Report: (a) requirements the spec asked for that are missing or partial; (b) behaviour in the diff that wasn't asked for (scope creep); (c) requirements that look implemented but where the implementation looks wrong. Quote the spec line for each finding. Under 400 words."

If the spec is missing, skip the Spec sub-agent and note this in the final report.

### 5. Adversarial pass

For protocol, session, bridge, retry or concurrent UI changes, ask an independent reviewer to challenge the integrated behavior using [failure scenarios](../../../docs/agents/testing-standards.md#session-writes). Start from the public interface and follow effects back to the displayed result. In particular:

- Hold a single ACK across a deadline, allow other incoming frames and suppress the next ACK. Verify which operation could actually have received confirmation.
- Compare EOF before transmission, during confirmation and after completion. Check the exact error and outbound count. Inspect queue progress and both applicable reconnect policies.
- Skip a snapshot, reverse completion order, switch targets or edit a same-name preset while work is pending. Check identity at dispatch, completion and retry.
- Exercise [retry across surfaces](../../../docs/agents/testing-standards.md#actions-across-surfaces). Check which operation owns each visible action after an unrelated success or a newer failure.
- Trace a claimed Kotlin write through generated bindings. Identify where mocks begin, how bytes were derived and what the tests really establish.

Select applicable cases. Report reproducible failures with a minimal schedule and expected vs observed outcome. Mark static hypotheses and checks that could not run. After fixes, repeat the affected cases and review the new integrated head. If independent execution is unavailable, state that limitation.

### 6. Aggregate

Present the two reports under `## Standards` and `## Spec` headings, verbatim or lightly cleaned. Do **not** merge or rerank findings, because the two axes are deliberately separate (see _Why two axes_).

Include adversarial findings under `## Adversarial` when applicable. Cross-reference overlapping findings by ID and distinguish unique defects from per-axis counts. State the tested head and pending checks.

End with a one-line summary: total findings per axis, and the worst issue _within each axis_ (if any). Don't pick a single winner across axes: that's the reranking the separation exists to prevent.

## Why two axes

A change can pass one axis and fail the other:

- Code that follows every standard but implements the wrong thing → **Standards pass, Spec fail.**
- Code that does exactly what the issue asked but breaks the project's conventions → **Spec pass, Standards fail.**

Reporting them separately stops one axis from masking the other.
