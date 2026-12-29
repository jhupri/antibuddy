# Provider Suite Refresh Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the approved 0.1.5 provider refresh, route identity fix, Usage/Statistics repair, and Monitor redesign.

**Architecture:** Keep provider configuration, credential protection, discovery, connection checks, and migration in the existing Rust core/provider/UI boundaries. Give repeatable providers stable account IDs so a route is identified by provider + account + model; retain Custom's current multi-card contract. Keep UI work in the TypeScript settings, provider actions, Usage, Monitor, and existing safe DOM/token system.

**Tech Stack:** Rust 2024, Serde, existing reqwest/provider adapters, TypeScript, Vite single-file UI, Node test runner, existing sidecar protocol.

**Spec:** `docs/design/provider-suite-refresh.md`

## Global Constraints

- Baseline version is `0.1.5`; preserve the current version bump edits.
- Provider setup choices are Magpie, OpenRouter, tokens.bd, and Custom.
- Magpie default URL is `http://127.0.0.1:3425/v1`; API key is optional; WinGet package ID is `yetone.Magpie.CLI`, invoked only after explicit consent, with official download fallback.
- tokens.bd default URL is `https://api.tokens.bd/v1`; model discovery is authenticated `GET /v1/models`.
- Keep prompt/response/tool payloads out of storage and logs; model tests use transient minimal inputs.
- Preserve URL validation, redirect blocking, bounded responses, protected key storage, safe DOM/CSP rules, Windows x64 support, no added dependencies, and UI bundle <512,000 bytes.
- Preserve retired-provider configuration, auth, and readable historical usage; remove only their Add Provider setup choices.
- Preserve all pre-existing uncommitted changes; do not reset or overwrite user work.

## Review Focus

1. Old config and auth migration is complete, fail-closed, and does not delete unrelated data.
2. Distinct accounts using the same model remain distinct routes; duplicate route identity cannot create coupled selections.
3. Provider connection status is not confused with successful model inference; inference cost is disclosed.
4. Usage data source, time range, and empty/error states stay consistent across Rust snapshot and UI.
5. Monitor session branches, keyboard/accessibility behavior, safe DOM, and bundle budget remain valid.

## File Map

- `crates/companion-core/src/config/**`: account-aware config, defaults, validation, migration, serialization tests.
- `crates/companion-core/src/models/routing/**`: route identity and distinct account routing.
- `crates/companion-providers/src/**`: Magpie/tokens.bd adapter and discovery contracts; keep provider policy in existing adapters.
- `crates/companion-ui/src/{types.rs,tools.rs,server.rs,openrouter.rs}` and tests: settings snapshot, save/test/discovery sidecar tools and migration/API boundary behavior.
- `crates/companion-cli/src/sidecar_ui/**`: fixed WinGet consent/install command and UI API wiring if command ownership is here.
- `ui/src/{types.ts,settings.ts,provider_actions.ts,provider_card.ts,custom_providers.ts,transport.ts,usage.ts,monitor.ts,styles.css}`: provider cards/actions, unique route chips, usage UI, Monitor presentation.
- `ui/tests/**`: owning UI behavioral/protocol tests and fixtures.
- `docs/design/provider-suite-refresh.md`, `docs/README.md`, `docs/PROJECT_CONTEXT.md`: approved design, index, and verified project state.
- `Cargo.toml`, `Cargo.lock`, `plugin/plugin.json`, `packages/npm/antibuddy/package.json`, and related version manifests: preserve and validate 0.1.5 sync.

## Tasks

### 1. Establish preserved workspace and contracts

- [ ] Record status and exact paths of existing edits; inspect their diffs before touching overlapping files.
- [ ] Confirm 0.1.5 manifests and the current tokens.bd discovery edits are internally consistent.
- [ ] Inspect the precise config, account, route, sidecar, settings, and auth migration types before choosing serialized field names.
- [ ] Add a ruling to this plan for any naming or migration detail not specified by the approved design.

**Check:** `git status --short`; inspect only changed diff hunks and focused source/test windows. No edits to existing dirty files in this task.

### 2. Add account-aware config and route identity (TDD)

- [ ] Add failing core config tests for repeatable Magpie, OpenRouter, and tokens.bd accounts; default setup and legacy singleton OpenRouter migration; deterministic account IDs; preservation of retired provider config/auth; preservation of historical usage.
- [ ] Add failing routing tests asserting uniqueness on provider/account/model and independent routes when two accounts expose the same model.
- [ ] Implement the smallest config, migration, auth-store, and route changes in `companion-core`.
- [ ] Add/adjust provider adapter tests for Magpie optional local auth and tokens.bd OpenAI-compatible discovery/default URL.
- [ ] Run owning Rust crate tests and formatting.

**Check:** `cargo test -p companion-core`; `cargo test -p companion-providers`; `cargo fmt --all -- --check`.

### 3. Add sidecar provider and model test actions (TDD)

- [ ] Add failing boundary tests for account-specific save/remove, connection check, selected-model inference check, discovery, and Magpie install consent request validation.
- [ ] Ensure model inference payload is minimal and transient, secrets stay in auth storage, and errors are sanitized.
- [ ] Implement sidecar wires and snapshot changes with Rust↔TypeScript fixture parity.
- [ ] Keep WinGet invocation fixed to the vetted package ID and fixed arguments; no execution on startup or before consent; return actionable unavailable/failure state and official fallback URL.

**Check:** `cargo test -p companion-ui`; focused `companion-cli` tests; protocol fixtures parse through UI tests.

### 4. Build provider settings and compact cards (TDD)

- [ ] Add UI tests first for the four choices, repeatable provider accounts, collapse summaries, provider/model tests, green last-success state, and inference-credit copy.
- [ ] Implement account cards and account-aware actions. Collapsed cards show account name, health, and enabled-model count.
- [ ] Retire obsolete provider setup controls and route their legacy state through the migration contract.
- [ ] Wire tokens.bd discovery to its verified default URL and authenticated model list.
- [ ] Add consent-first Magpie install flow, empty key support, local health/discovery, and fallback link.

**Check:** `npm --prefix ui test`; `npm --prefix ui run typecheck`; `npm --prefix ui run build`.

### 5. Fix Usage/Statistics and Monitor (TDD)

- [ ] Trace stored usage through database rollup, sidecar snapshot, protocol parsing, time-range selection, and chart rendering; write a regression test for the first observed broken boundary.
- [ ] Fix the source contract and add tests for recorded usage, empty data, and unavailable/error states.
- [ ] Add Monitor behavior tests for active session/model/token flow/health priority, quota details below, and existing session-state branches.
- [ ] Implement dark colorful M3 Expressive styling using existing tokens and safe DOM; preserve keyboard focus and contrast.

**Check:** UI tests/typecheck/build; relevant Rust usage and sidecar tests.

### 6. Independent review and fixes

- [ ] Dispatch a separate reviewer after implementation to inspect the full diff against the spec, security invariants, migration, routing, UI, tests, and bundle output.
- [ ] Run CodeRabbit local review when authentication is available; inspect its auth instructions first.
- [ ] Fix every valid finding and rerun the owning checks.

### 7. Full verification and context update

- [ ] Run `npm --prefix ui run typecheck`, `npm --prefix ui test`, and `npm --prefix ui run build`.
- [ ] Run Rust crate tests and `./scripts/agent_check.sh`; report toolchain/system blockers exactly if any gate cannot execute.
- [ ] Build/run the local app and perform Windows browser UI smoke for provider setup, account route selection, Usage, and Monitor.
- [ ] Update `docs/README.md` if the design doc index requires it.
- [ ] Update `docs/PROJECT_CONTEXT.md` with changed behavior and actual verification output only.
- [ ] Inspect final status and diff for unintended edits; do not commit, push, publish, or merge without separate scope authorization.

## Execution Ledger

- Initial workspace is on `main` with user-owned uncommitted edits across provider discovery, manifests, tests, generated UI, and project context. Preserve them.
- `docs/design/provider-suite-refresh.md` is approved and already present as an uncommitted file.
- Existing Rust toolchain note from project context: Windows GNU builds may require unavailable `dlltool.exe`; re-check actual output before reporting a blocker.


## Rulings

- **Account config:** Repeatable provider accounts use stable lowercase IDs containing only `[a-z0-9-]`. Magpie, OpenRouter, and tokens.bd use account arrays; Custom retains its current cards. Credential files remain provider-scoped under protected `auth/` directories. Magpie defaults to `http://127.0.0.1:3425/v1` and permits an empty key; tokens.bd defaults to `https://api.tokens.bd/v1` and requires Bearer auth.
- **Migration:** Parse legacy config before strict current-schema deserialization, migrate a singleton OpenRouter config/key into a named account once, preserve Custom cards, keep retired provider config/auth and `usage.db` untouched, and delete legacy `auth/openrouter.json` when the migrated `"openrouter"` account is deleted. Migration must be explicit and atomic/fail-closed through the existing safe file layer.
- **Route identity:** A route is `(provider, account_id, upstream_model)`. CloudCode picker IDs, slugs, and placeholder enums must remain unique for each route. Remove the three duplicate custom injection loops and retain legacy canonical-route parsing where existing persisted usage needs it.
- **Sidecar actions:** Connection tests validate endpoint/auth without inference; model tests use a minimal transient request and report latency with a credit-use notice in UI. Discovery returns validated model IDs. Magpie installation requires explicit consent, fixed WinGet arguments, never runs at startup, and returns the official releases link when WinGet is unavailable or fails.
- **Versioning:** Sync Python package metadata to the 0.1.5 baseline with the other manifests.

## Workspace note

Task 1 inspection found existing uncommitted changes in provider discovery, UI, tests, generated UI, manifests, and project context. Those edits are preserved and must be reviewed in place before any overlapping change.
