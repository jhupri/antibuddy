---
title: Provider Suite Refresh
description: Design and acceptance criteria for provider accounts, model routing, Usage, and Monitor updates.
status: canonical
last_verified: 2026-12-28
---

# Provider Suite Refresh

## Goal

Refresh AntiBuddy from the 0.1.5 baseline with four user-facing provider choices—Magpie, OpenRouter, tokens.bd, and Custom—while fixing model selection and Usage/Statistics visibility and refreshing Monitor for dark Material 3 Expressive styling.

## User decisions

- Magpie means yetone/Magpie, the local gateway. Offer consented WinGet installation; after install, use `http://127.0.0.1:3425/v1`, allow an empty API key, and verify the running service. If WinGet is unavailable or fails, offer the official Magpie download page.
- OpenRouter and Magpie support multiple named accounts. Custom already supports multiple named cards. tokens.bd is a separate, repeatable provider with its own model discovery.
- New setup exposes Magpie, OpenRouter, tokens.bd, and Custom. Remove Gemini, Codex, Ollama Cloud, Local Ollama, and OpenCode Go from Add Provider choices without deleting their existing saved config or auth.
- Provider connection test checks credentials and endpoint. Test model sends a minimal inference request and reports result/latency; the UI warns that it can consume provider credits.
- Collapsed configured cards show account name, health, and enabled-model count only. Successful live/connected checks use green status styling.
- The model switcher shows one entry per unique provider/account/model route, with account labels, and never links one duplicate chip to multiple routes.
- Monitor prioritizes live session activity, active model, token/request flow, and health; quota details follow. Usage/Statistics must show valid stored traffic and clear empty/error states.

## Design

Use the existing Rust sidecar and TypeScript Aux Panel patterns. Introduce account-aware provider configuration and stable route identity for repeatable Magpie/OpenRouter/tokens.bd accounts; keep Custom on its existing multi-card model. Use the existing OpenAI-compatible discovery path for tokens.bd with base URL `https://api.tokens.bd/v1` and `GET /v1/models` using Bearer auth. Keep keys in the existing protected auth store and do not log them.

Run WinGet only after an explicit in-product consent action, with a fixed package ID and arguments (no user-supplied shell text). Report install progress/failure, then detect the local gateway and open its UI. Provide an official download link as the fallback. Never auto-install on startup.

Fix switcher duplicates at the source list boundary and preserve distinct account routes. Trace Usage/Statistics from persisted usage data through sidecar snapshot to UI, then repair the failed contract or condition. Restyle Monitor using the current safe-DOM and M3 token system while preserving its session-state branches and accessibility.

## Scope and data handling

- Keep retired-provider config/auth and enabled models intact; remove only their Add Provider setup choices. Keep historical usage records readable.
- Keep prompt/response/tool payloads out of storage and logs. Model test payload is transient and minimal.
- No dependency addition. Keep Windows x64 behavior, safe DOM, CSP, URL validation, redirect blocking, bounded responses, and the single-file UI size budget.

## Acceptance checks

- Fresh settings present the four provider choices; existing OpenRouter and Custom data migrate to named account cards; retired provider saved config and auth remain preserved on disk while retired cards stay hidden when unconfigured.
- Magpie consent/install, missing WinGet fallback, local health, optional key, and model discovery work; tokens.bd discovery uses the verified URL and only returns validated model IDs.
- Connection and model tests give actionable success/failure states; success styling reflects the latest successful checks.
- Duplicate route chips no longer appear or select each other; same model on different accounts remains independently selectable.
- Usage/Statistics renders recorded usage and explicit empty/disconnected states; Monitor remains correct in all session branches and meets the M3 visual direction.
- UI typecheck/tests/build, Rust tests/primary gate where available, and a live Windows browser UI smoke pass. Update `docs/PROJECT_CONTEXT.md` with real results.
