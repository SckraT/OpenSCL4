---
name: implement
description: "Implement one OpenSCL4 ticket or correct its assigned PR."
disable-model-invocation: true
---

1. Read the [agent workflow](../../../docs/agents/agent-workflow.md#establish-scope). For a referenced issue, fetch the body, comments and dependencies and state its title. Identify the requested entry point and the observable acceptance criteria.
2. In the assigned worktree, check `git status --short --branch --untracked-files=all` and resolve the base and `HEAD` separately with `git rev-parse --verify`. Check that the prerequisite commits or agreed interfaces are available. For a correction keep the original PR base and head branch. Preserve unrelated work.
3. Follow [AGENTS.md](../../../AGENTS.md) to choose the client and domain skills. For behavior changes use [tdd](../tdd/SKILL.md) and run the narrowest applicable [checks](../openscl4-checks/SKILL.md) after each change. For shared code check [affected consumers](../../../docs/agents/testing-standards.md#shared-contracts).
4. Commit the intended changes on the assigned task branch. Check the full diff and repeat [review and corrections](../../../docs/agents/agent-workflow.md#review-and-corrections) on the final commit. Report any remaining blockers.
5. Follow the [handoff rules](../../../docs/agents/agent-workflow.md#handoff) for the requested delivery. When publishing, use [pr](../pr/SKILL.md) and update the assigned draft.
