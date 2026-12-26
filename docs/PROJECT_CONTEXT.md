# PROJECT_CONTEXT — AntiBuddy

## Current State
- **Repo:** `https://github.com/jhupri/antibuddy` (standalone non-fork `main`, `v0.1.3` public GitHub Release)
- **Active Branch:** `feat/custom-providers-monitor-dark` (PR [#2](https://github.com/jhupri/antibuddy/pull/2), Windows x64 cutover applied; release `v0.1.4` pending green CI)
- **Version:** `0.1.4-dev.0` (local development; no release published)
- **Isolation:** Strictly in-repo development — **not** installed or connected to the user's live Antigravity installation.

## Latest Changes (Custom Providers + Custom Models + Monitor Donut + Dark-Only + Sidecar-Only)
1. **Removed Left-Sidebar MCP Entrypoint (`mcp_config.json` / `antibuddy mcp`):**
   - Removed `plugin/mcp_config.json`, `crates/companion-cli/src/mcp.rs`, `ui/src/mcp_bridge.ts`, and `Commands::Mcp` (`EMBEDDED_PLUGIN_FILES` is now 8 files). Opening AntiBuddy from **Plugins > AntiBuddy** opens directly in the right-side Sidecar Aux Pane without an extra stdio process.
2. **Multiple Custom Providers + Custom Model IDs:**
   - **Rust (`companion-core`, `companion-providers`, `companion-proxy`, `companion-ui`, `companion-cli`):** Added `CustomProviderConfig` (`id`, `name`, `dialect: openai | anthropic`, `base_url`, `enabled_models`, `timeout_secs`), `CustomAuthStore` (`0700` `auth/custom/` + `0600` `<id>.json`), `RedactedCustomProviderConfig`, `ProviderId::Custom` (`custom--<id>~s<model>` routing), `CustomOpenAiProvider` (`ChatCompletionAdapter`) & `CustomAnthropicProvider` (`AnthropicMessagesAdapter`), disjoint `M1200..=M1299` CloudCode picker slots, custom Ollama Cloud model admission, and `test_connection_with_args`.
   - **UI (`ui/src/custom_providers.ts`, `settings.ts`, `provider_card.ts`, etc.):** Added `+ Custom provider` (`providers.custom` multi-provider cards with Name, auto-slugged ID, Dialect, Base URL, API Key, custom model IDs, Test, Save, Remove), `+ Add custom model` inputs on Gemini, Ollama Cloud, Local Ollama, OpenRouter, and OpenCode Go (Codex unchanged), and `Cancel` buttons on unconfigured expanded provider cards.
3. **Dark-Only M3 Expressive UI & Monitor Live-Cache SVG Donut Chart:**
   - Locked `ui/src/style.css`, `ui/src/dom.ts`, `ui/src/lifecycle.ts`, and `ui/src/app.ts` to Dark Mode only (`color-scheme: dark`, `#a8c7fa` dark brand).
   - Added `[data-active-model-donut]` SVG Donut Chart (`ui/src/monitor.ts`, zero `innerHTML`) showing live `Cached In`, `New Input`, `Output`, `Thinking` tokens and `Cache Hit %` for the currently active model.

## Verified
- Targeted library tests (`cargo test -p companion-core -p companion-providers -p companion-proxy -p companion-ui`): **passed** (`297`, `282` + 1 ignored, `191`, `48`; 0 failures). Full `cargo test --workspace --no-fail-fast`: **not clean** — 1 failure in `install_lifecycle::install_and_uninstall_respect_explicit_config_flag_and_fail_closed_on_invalid_or_symlink` (line 587 expects uninstall exit 0, observed exit 1); the remaining targets passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: **passed** (0 warnings).
- `cargo fmt --all -- --check`: **passed**.
- `npm --prefix ui run typecheck && npm --prefix ui test && npm --prefix ui run build`: **306/306 passed** (54 suites), `ui/dist/index.html` (`354,484` B < `512,000` B, LF-only).
- Chrome CDP `e2e/run_e2e.py --suite ui-smoke --binary target/debug/antibuddy.exe --repo-root . -v`: **9/9 passed** (6.44s).
 Local branch `feat/custom-providers-monitor-dark` not yet pushed/released; `cli_integration::install_and_uninstall_respect_explicit_config_flag_and_fail_closed_on_invalid_or_symlink` hits Windows file lock on `LocalAppData\antibuddy` while live `antibuddy.exe` runs; optional future fix for reviewer minor items (4: `test_connection_with_args` clear-key fallback, 5: preserve custom model input on validation failure).
- **Platform & Packaging Cutover:** Windows x64 only (Windows 11 supported; Windows 10 22H2 best-effort and unsupported). GitHub Releases ZIP + npm/npx (@antibuddy/win32-x64) retained; PyPI/uvx and macOS/Linux release/CI requirements retired.
