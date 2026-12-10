# AGENTS.md

## Current project

OpenSCL4 uses Compose in `android/` and Slint in `desktop/`, with shared device protocols and client rules in `lib/`. For architecture, checks and documentation generation, read `docs/development.md`; for packaging and platform release gates, read `docs/build-release.md`.

For device control or profile migration work, confirm the target entry point before editing. [Migration boundaries](docs/development.md#device-control-during-the-migration)

`gui/` is the legacy libcosmic client, not the current desktop release. See `docs/history/upstream.md` when changing inherited identities, attribution or historical assets.

## Coding standards

Reviews and implementation follow `docs/agents/review-standards.md`; tooling covers formatting and lints, the document covers the rules tooling cannot check.

## Agent skills

### Issue tracker

Tasks and specs use GitHub Issues in SckraT/OpenSCL4; PRs are not a request surface. `to-tickets`, `triage`, `wayfinder` and `to-spec` read and write them. Before working with tickets, read `docs/agents/issue-tracker.md`.

### Triage labels

One `bug`/`enhancement` category label plus one of the five canonical state labels. Before triage, read `docs/agents/triage-labels.md`.

### Domain docs

Single-context: root `GLOSSARY.md` (Russian vocabulary) and `docs/adr/`. Before exploring the codebase, read `docs/agents/domain.md`.

### Desktop UI kit

Before changing the Slint window in `desktop/ui/`, read its contract `desktop/ui/UI_KIT.md` (tokens, components, states, responsive rules, localization sources and the screens that exist), the procedure in `desktop/ui/GUIDE.md` and the donor record in `desktop/ui/SOURCE.md`. `.agents/skills/use-openscl4-ui-kit/SKILL.md` is the order of work and verification for a UI change.
