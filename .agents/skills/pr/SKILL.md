---
name: pr
description: "Write or update an OpenSCL4 PR body and hand off a reviewed draft with evidence for the tested commit."
metadata:
    credits:
        skill: show-me
        author: Dex Horthy
        organisation: Humanlayer
        url: "https://github.com/humanlayer/skills/blob/main/plugins/show-me/skills/show-me/SKILL.md"
---

Follow the [handoff rules](../../../docs/agents/agent-workflow.md#handoff). For a correction update the existing PR on its assigned branch. DSH leaves the PR in draft with `Refs #NUMBER` for Codex unless explicitly authorized otherwise. Omit inapplicable template lines and keep private paths and raw logs out of the PR.

```markdown
## Summary

<change, scope and linked issue>
<base and head SHAs, prerequisite revisions for dependent work>
<affected operations and consumers, previous and new behavior, scope decision>

## Evidence

- **Before:** <screenshot/output/failing test run>
  **After:** <screenshot/output/passing test run>
- <issue criterion> → <entry point and scenario> → <result at SHA> → <command or run link>

## Review and verification

- <reviewed SHA, review axes, findings, fix SHA and retest result for each round>
- <CI links for this head and any skipped jobs>
- <inherited evidence with original revision and reason, pending checks and unverified environments>

## Merge Danger

**Door:** <one-way or two-way>

<optional: description>

**Blast Radius:** <one-word description>

<optional: potential ramifications of merge>
```

## Sections

Skip all preambles and keep prose brief. Use the user's domain language from `GLOSSARY.md`.

### Summary

Use a short description for a simple change. When a visual helps, pick the smallest view that makes the key point clear.

- Show logic or an algorithm as pseudocode:

```text
on(save)
  if content is unchanged
    return cached result
  write new content
  return fresh result
```

- Show runtime control flow as a call tree:

```text
submitForm
  createSession
    persistPrompt
    launchAgent
  navigateToSession
```

- Show UI structure as a component tree, including state and module boundaries that matter:

```text
<SessionPage> (apps/example/src/routes/session.tsx)
  useSessionEvents()
  <SessionToolbar>
    <RunSkillButton> (packages/ui)
```

- Show file responsibility or a broad refactor as a shallow file tree:

```text
src/
├── commands/       # parses user actions
├── sessions/       # owns session state
└── transport/      # sends API requests
```

- Show component interaction, control flow, or data flow with Mermaid:

```mermaid
sequenceDiagram
    participant User
    participant UI
    participant Daemon
    User->>UI: choose command
    UI->>Daemon: send expanded prompt
    Daemon-->>UI: stream result
```

- Use `diff` when the point is what changes and the surrounding shape already exists. Match the diff shape to the topic.

For a component change:

```diff
 <SessionPage>
   useSessionEvents()
   <SessionToolbar>
+    <RunSkillButton />
   <SessionTimeline>
+    <SkillResultCard />
```

For a file-layout change:

```diff
 src/
 ├── commands/
+│   └── show-me.ts       # expands the slash command
 ├── sessions/
-└── transport.ts
+└── transport/
+    ├── client.ts
+    └── stream.ts
```

For a call-tree or call-stack change:

```diff
 submitForm
   createSession
     persistPrompt
+    expandSkillMention
     launchAgent
-  navigateToSession
+  navigateToSession
+    subscribeToEvents
```

For a state or control-flow change:

```diff
 on(save)
-  write content
+  if content is unchanged
+    return cached result
+  write new content
+  invalidate cache
```

- Show the whole block when most of it is new, when omitted context would hide ownership or order, or when the user needs a copyable target shape:

```ts
function expandSkill(command: string): string {
    const skillName = command.slice(1);
    return `use the ${skillName} skill`;
}
```

#### Guidance

Place each visual next to the short text it supports. Keep only the calls, files, props, states, and boundaries needed to answer the user's current question or the options to resolve the current discussion point.

You may use one of these, you may use several, it is unlikely you will use all of them. Use your judgement and don't overwhelm the user.

### Evidence

Concrete evidence that the change works. Show a before and after.

Screenshots are S-tier - when the environment is set up for it and the change is visual.

Execution-based evidence is A-tier. Test results, console output. Show the exact test that now fails and passes, using pseudocode.

Map each required issue criterion to its normal entry point, scenario, result at the checked SHA and a command or run link. Group criteria that share evidence. Label Bluetooth results as virtual device, capture replay or physical hardware. List any required check awaiting a result as **Pending**, with the scenario still to run. [Checks](../openscl4-checks/SKILL.md)

For UI evidence, name the source revision and binary hash. Distinguish headless tests, actual shell input and device runs. For shared behavior, include an unchanged control case. Keep self-review and independent review distinct. Recheck the published head and update pending items after CI finishes.

Use the issue tracker rules to choose closing or reference links for each ticket. [Issue completion](../../../docs/agents/issue-tracker.md#completing-implementation-tickets)

### Merge Danger

Describe whether it's a one-way or two-way door. You can walk back through two-way doors, but not one-way doors. A PR that is cheap to roll back is lower risk. Changes that involve destructive actions or hard-to-reverse decisions are one-way doors.

The blast radius is the potential impact or scope of the changes introduced by this PR. Consider all possibilities. Examples are layout shift, breakages for consumers, mobile responsiveness, etc.
