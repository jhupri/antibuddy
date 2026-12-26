# PROJECT_CONTEXT — AntiBuddy

## Current State
- **Repo:** `https://github.com/jhupri/antibuddy` (standalone non-fork `main`, `v0.1.1` public GitHub Release)
- **Version:** `0.1.1`
- **Isolation:** Strictly in-repo development — **not** installed or connected to the user's live Antigravity installation.

## Latest Changes (M3 Expressive + MCP Sidebar + Clean Providers + Full Telemetry)
1. **Complete Branding Cleanup:**
   - Removed remaining old brand references across `ui/` (`.antibuddy-root`, `@container antibuddy`, `antibuddy-refresh`, `AntiBuddy sidecar connection`, `whats_new.json`), `plugin/` (renamed `skills/companion/` -> `skills/antibuddy/`), `crates/companion-cli/`, `README.md`, `README.zh-CN.md`, `docs/CHARTER.md`, `docs/README.md`, and `e2e/cdp_smoke.py`.
2. **Left Sidebar Full-Screen Dashboard + Sidecar Aux Pane (`antibuddy mcp`):**
   - Added `#![forbid(unsafe_code)]` stdio MCP App server (`crates/companion-cli/src/mcp.rs`) exposing `open_dashboard` (`aux_pane` + `global` entrypoints) and `ui://antibuddy/dashboard.html`.
   - Added `plugin/mcp_config.json` and embedded/patched it in `install/bundle.rs` and `install/windows_plugin.rs` alongside `sidecars/proxy/sidecar.json` (`SIDECAR_UI_ENTRYPOINT_AUX_PANE`).
3. **Material 3 Expressive UI/UX & Full Telemetry (`ui/`):**
   - Added 3-tier M3 Expressive tokens (`--md-ref-*`, `--md-sys-*`), tonal surfaces, pill controls, spring motion, and responsive `@container antibuddy (min-width: 720px)` 2-column Bento Grid for full-screen Monitor & Usage.
   - Clean Day-0 Settings (`ui/src/settings.ts`): hides unconfigured provider cards behind `+ Add provider` pills (`[data-add-provider]`) until connected/selected.
   - Full Telemetry (`ui/src/usage.ts`): renders `In`, `Cached In` (`%`), `Cache Write`, `Out`, `Think` (`reasoning_tokens`), `Cost`, and `Cache Saved` in both the Usage summary strip and per-model/provider breakdowns alongside Monitor's live quotas & reset countdown timers.

## Verified
- `cargo test --workspace --no-fail-fast`: **passed** (0 failures).
- `cargo clippy --workspace --all-targets -- -D warnings`: **passed** (0 warnings).
- `npm --prefix ui run typecheck && npm --prefix ui test && npm --prefix ui run build`: **304/304 passed** (54 suites), `ui/dist/index.html` (`338,809` B, LF-only).
- Chrome CDP `e2e/run_e2e.py --suite ui-smoke`: **8/9 passed** (1 pre-existing `origin/main` `mergeUsageModelRows` `4 != 7` assertion).
