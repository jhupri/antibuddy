# PROJECT_CONTEXT — AntiBuddy

## Current State
- **Branch:** `antibuddy-dev` (cleanly rebased/reset from `origin/main` `14ee2b4`, `Jacksunwei/agy-companion` fork at `https://github.com/jhupri/antibuddy`)
- **Version:** `0.1.0-dev.0` across `Cargo.toml`, `plugin/plugin.json`, `packages/npm/antibuddy/package.json`, and `packages/python/pyproject.toml`
- **Scope:** Clean, feature-parity rebrand of `agy-companion` -> **AntiBuddy** (`antibuddy`) with **no extra features** added and **zero connection** to the user's live Antigravity installation.

## What Changed
1. **Core, Providers, Proxy, UI & CLI Rust Crates (`Cargo.toml`, `crates/`):**
   - Binary renamed to `antibuddy` (`crates/companion-cli/Cargo.toml`), internal workspace crate names (`companion-*`) and `agyc:`/`agyc-` wire prefixes preserved.
   - Env vars & paths updated to `ANTIBUDDY_CONFIG`, `ANTIBUDDY_UI_HTML`, `ANTIBUDDY_BIN`, `ANTIBUDDY_HOOK_ACTIVE`, `ANTIBUDDY_PARENT_HYBRID_ACTIVE`, `ANTIBUDDY_ORIG_`, `antibuddy.fish`, `# >>> antibuddy` / `# <<< antibuddy <<<`, `antibuddy` config/data/plugin dirs, and `antibuddy-local` placeholder key.
   - GitHub repo/release/npm/PyPI URLs updated to `jhupri/antibuddy`, `antibuddy` on npm, and `antibuddy` on PyPI.
2. **Plugin & Fresh Logo (`plugin/`):**
   - Fresh `128x128` SVG logo in `plugin/assets/logo.svg` (mirrored 1:1 in `ui/src/brand_logo.ts`).
   - Updated `plugin/plugin.json` (`name: "antibuddy"`, `displayName: "AntiBuddy"`), `plugin/sidecars/proxy/sidecar.json`, `plugin/scripts/run-antibuddy.sh` (renamed from `run-companion.sh`), `plugin/README.md`, and `plugin/skills/{companion,lead-worker}/SKILL.md`.
3. **Sidecar Web UI (`ui/`):**
   - Updated `ui/index.html`, `ui/package.json` (`antibuddy-ui`), `ui/package-lock.json`, `ui/src/{app,banners,brand_logo,catalogs,dom,footer,update_header,whats_new}.ts`, `ui/src/whats_new.json`, tests, and fixtures.
   - Rebuilt `ui/dist/index.html` (`330.50 kB`, under `512,000` B).
4. **Packaging, Scripts, Docs & Attribution (`packages/`, `scripts/`, `.github/`, root):**
   - Renamed `packages/npm/agy-companion/` -> `packages/npm/antibuddy/` (`bin/antibuddy.js`, `@antibuddy/*` platform packages) and `packages/python/python/agy_companion/` -> `packages/python/python/antibuddy/`.
   - Added `NOTICE` (Apache-2.0 upstream attribution to `Jacksunwei/agy-companion`), preserved `LICENSE`, updated `README.md`, `README.zh-CN.md`, `CHANGELOG.md`, `AGENTS.md`, `CONTRIBUTING.md`, `SECURITY.md`, `.github/` templates/workflows, and `scripts/`.
5. **E2E Suite (`e2e/`):**
   - Updated E2E tests, harness (`env.py` Windows `.exe` resolution), and `test_ui_smoke.py` for `antibuddy`.

## Verified
- `cargo test --workspace --no-fail-fast`: **1,073 passed, 0 failed, 1 ignored** (`companion-cli` 256, `companion-core` 294, `companion-providers` 282 + 1 ignored, `companion-proxy` 190, `companion-ui` 51).
- `cargo clippy --workspace --all-targets -- -D warnings`: **passed** (0 warnings).
- `cargo build -p companion-cli`: **passed** (`antibuddy 0.1.0-dev.0`).
- `npm --prefix ui run typecheck && npm --prefix ui test && npm --prefix ui run build`: **302/302 tests passed** (53 suites), `ui/dist/index.html` built (`330.50 kB`).
- `node --test packages/npm/antibuddy/test/shim.test.js`: **8/8 passed**.
- `python -B -m unittest discover -s scripts -p "test_*.py"`: **112 passed, 2 skipped, 1 Windows symlink privilege error** (`WinError 1314` in `test_check_plugin_logo.py::test_rejects_symlink_traversal_and_oversized_files`).
- `python -B e2e/run_e2e.py --suite all --workers 4 --binary target/debug/antibuddy.exe --repo-root . -v` (without Chrome): **49 passed, 11 skipped** (POSIX-only skipped on Windows).
- `AGY_E2E_CHROME_BIN="C:\Program Files\Google\Chrome\Application\chrome.exe" python -B e2e/run_e2e.py --suite ui-smoke --binary target/debug/antibuddy.exe --repo-root . -v`: **8/9 passed** (including `test_ui_smoke_live_sidecar_web_ui_per_session_monitor_and_theme_sync` and `test_ui_smoke_footer_health_popover_and_ram_telemetry`); 1 pre-existing `test_ui_smoke_deepseek_suffix_free_settings_monitor_and_usage` assertion (`4 != 7` model rows).

## Remaining / Risks
- Changes are local on `antibuddy-dev` (not committed or pushed to `origin` yet).
- `scripts/check.py --profile repo --verify-ui-build` reports: (a) `0.1.0-dev.0 <= origin/main (0.5.8-dev.0)` until `origin/main` or the version-check baseline is updated for the fork, (b) `ui/dist/index.html` dirty until committed, and (c) Windows WSL `bash -n` path issue (Git Bash `bash -n` passes).
