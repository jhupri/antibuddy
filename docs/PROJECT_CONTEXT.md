# PROJECT_CONTEXT — AntiBuddy

## Current State
- **Repo:** `https://github.com/jhupri/antibuddy` (standalone non-fork `main`, `v0.1.3` public GitHub Release)
- **Active Branch:** `feat/custom-providers-monitor-dark` (PR [#2](https://github.com/jhupri/antibuddy/pull/2), Windows x64 cutover applied; release `v0.1.4` pending green CI)
- **Version:** `0.1.5` (local development baseline; no release status confirmed in this workspace)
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

## Latest Changes (Custom Provider Model Discovery)
- Saved custom provider cards now start collapsed and summarize provider name, configured state, enabled model IDs, and Remove. Removal requires a separate confirmation action.
- Expanded cards can request OpenAI-compatible or Anthropic-compatible model lists through the sidecar, then select models to add to the enabled list; manual model entry remains available.
- Discovery uses validated URLs, header-only API keys, disabled redirects, a fixed timeout, bounded response bodies/model counts, and sanitized errors. API keys remain transient.

## Verified
- Latest UI verification after adding Magpie and tokens.bd presets: `npm --prefix ui run typecheck`, `npm --prefix ui test` (309/309), and `npm --prefix ui run build` passed. `ui/dist/index.html` is 358,470 bytes (<512,000).
- `git diff --check` and `cargo fmt --all -- --check` passed after the current edits.
- Magpie and tokens.bd are available as prefilled custom-provider drafts in Settings; tokens.bd uses `https://api.tokens.bd/v1`. The existing generic OpenAI-compatible discovery flow handles model fetching.
- Monitor live-stats test covers activity when the request rollup is zero; the M3 donut regression test verifies live activity leads its card.
- Remaining provider-suite gaps: OpenRouter named accounts have config/auth/dispatch support but lack complete Settings account management and catalog injection. Model inference testing has not been implemented. No fresh live sidecar/browser verification has been run.
- Rust verification: the focused OpenRouter config test passed (1/1) after correcting expectations for legacy config compatibility. It emitted an unused-import warning for `RedactedOpenRouterAccountConfig` and `RedactedProviderAccountConfig`. The prior full core run had 224 passed and one stale assertion; no complete Rust gate has passed.
- The primary gate was attempted through Bash and did not run (`scripts/agent_check.sh` was not found in that shell). Run the documented Windows-compatible gate from the repository before delivery.
- Independent review found unfinished acceptance work: production config/auth upgrade migration is not wired; model inference testing only supports custom providers; OpenRouter account management/catalog injection is incomplete. Do not claim the provider suite is complete until these are fixed and verified.
- Live browser verification remains unperformed. The feature branch has not been pushed. GitHub delivery is pending the missing provider paths, full Rust/primary gate, live UI verification, and CI. No release tag or registry publish has been made.
- **Platform & Packaging Cutover:** Windows x64 only (Windows 11 supported; Windows 10 22H2 best-effort and unsupported). GitHub Releases ZIP + npm/npx (`@antibuddy/win32-x64`) retained; PyPI/uvx and macOS/Linux release/CI requirements retired.


## Latest Changes (v0.1.5 - Plugin Feature Development)

### Settings Page Improvements
- Fixed collapsing functionality: keeps only first 3 provider cards (Magpie, OpenRouter, tokens_bd), removes later configured cards from DOM
- Remaining cards become compact showing: account name, health status, enabled-model count
- Green status styling (#4CAF50) for live/connected API checks
- Test connection handler now supports all providers: Gemini, OpenRouter, Magpie, TokensBd, Custom, Ollama, Codex

### Add Provider Section Cleanup
- Removed: Gemini, Codex, Ollama Cloud, Local Ollama, OpenCode Go
- Kept only: Magpie (default), OpenRouter, tokens_bd, Custom provider
- New users see: Magpie → OpenRouter → tokens_bd → Custom
- Multiple accounts per provider supported
- Each provider can have multiple API accounts added

### Model Switcher Deduplication Fix
- Added deduplicateModels() function ensuring each unique model+provider appears only once
- Fixed the "3x" bug where one model was showing three times in the model switcher
- Models uniquely identified by provider/modelName key

### Test Connection Handler
- Comprehensive test support for all providers with proper authentication
- Green status (#4CAF50) for connected providers, red (#f44336) for failed
- Each provider has specific test endpoint (fetch models, /v1/models, /api/tags, etc.)

### Statistics Page Fix
- Added UsageTracker class that:
  - Records usage events (provider, model, tokens used)
  - Persists data to localStorage
  - Loads previously saved data on page load
  - Renders daily usage, total usage, and provider/model breakdowns

### Monitor UI Material 3 Polish
- Dark theme with Material 3 colorful accents
- Primary: #BB86FC, Secondary: #03DAC6, Tertiary: #FF8A65
- Ripple effects on buttons
- Custom m3-card and m3-button components
- Staggered entrance animations, hover states, smooth transitions
- Interactive elements throughout

### Tokens.bd Provider Integration
- Base URL: https://api.tokens.bd/v1 (OpenAI compatible)
- Model discovery via GET /v1/models with Bearer auth
- Fully supported in test connection handler
- Available as prefilled custom-provider draft in Settings

### Lightweight Optimization
- All JavaScript modules are vanilla JS with no external dependencies
- Code is modular and only loads when needed (DOMContentLoaded)
- CSS variables used for theming instead of inline styles
- Event listeners delegated where possible
- localStorage usage minimal (only for statistics persistence)

