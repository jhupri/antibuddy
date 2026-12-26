# AntiBuddy Update and Release Plan

> **For agentic workers:** Execute the steps in order and retain all existing project security and test invariants.

**Goal:** Deliver AntiBuddy `0.1.4` and enable installed users to find it via the existing updater.

**Architecture:** Keep hourly release checks and click-to-install behavior. Update product docs, then use the feature PR and stable release pipeline.

**Tech Stack:** Existing Rust updater, TypeScript UI, GitHub Actions release pipeline.

**Spec:** `docs/design/update-and-release.md`

## Global Constraints
- No automatic installation without a user click.
- Do not publish until PR/CI is green.
- No prompt/response retention, no unsafe Rust, and no UI unsafe DOM sinks.

## Review Focus
- Ensure docs distinguish update checks from installation.
- Ensure the stable version is `0.1.4`, not `0.1.4-dev.0`.
- Confirm one-click update uses the currently recorded install channel and restart guidance remains.
- Confirm no live release/tag is published before successful CI.

---

### Task 1: Update docs and release notes

**Files:** `README.md`, `plugin/README.md`, `CHANGELOG.md`, `docs/PROJECT_CONTEXT.md`

- [ ] Remove stale mentions of the left-sidebar full-screen dashboard.
- [ ] State that Advanced auto-check checks hourly but does not install; manual Update performs the installation.
- [ ] Add concise 0.1.4 unreleased highlights and restart/reopen guidance.
- [ ] Verify links and wording against current updater behavior.

### Task 2: Verify and deliver PR

**Files:** All changes on `feat/custom-providers-monitor-dark`

- [ ] Run Rust formatting, Clippy, library tests, UI typecheck/tests/build, repo gate, and Chrome CDP UI smoke.
- [ ] Record known Windows gate limitations accurately; do not weaken tests.
- [ ] Push branch and open PR against `main` with the verification evidence.
- [ ] Wait for CI and fix genuine failures.

### Task 3: Merge and publish stable update

- [ ] After CI passes, squash-merge according to repository policy.
- [ ] Prepare release `v0.1.4` from merged `main`, update changelog links and release notes, and run release validation.
- [ ] Publish only after required release checks pass.
- [ ] Give installed-user instructions for Settings > Advanced > Auto-check for updates, manual Check for updates, Update, and app restart/reopen.
