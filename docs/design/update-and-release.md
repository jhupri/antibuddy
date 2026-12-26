---
status: canonical
last_verified: 2026-12-26
summary: 'Existing AntiBuddy update checks, one-click install behavior, and stable release requirements.'
read_when: 'Changing update checks, one-click upgrades, or release steps.'
---

# AntiBuddy Update and Release Design

## Decision
Reuse the existing update system; do not add a second updater. The Advanced setting controls hourly checks for a newer published GitHub release. It does not install updates automatically. A user can manually check and click the existing Update action; the package-runner follows the install channel, then the app presents the existing restart/reopen guidance.

## Release behavior
Pushed branches and development versions are not installable through the stable update checker. Update availability begins only after a stable GitHub release is published. The current feature branch is `0.1.4-dev.0`; after review and green CI, prepare and publish `v0.1.4`.

## Scope
- Correct stale product documentation that still describes the removed left-sidebar dashboard.
- Explain automatic checks vs. manual one-click installation and restart/reopen.
- Add concise user-facing release notes for provider/model, Monitor, theme, and sidebar changes.
- Verify locally, push a feature PR, wait for CI, merge, then publish the approved stable release.

## Safety
Never silently install updates. Do not publish a tag or stable artifact before PR/CI success. Keep existing supported install-channel and permission checks.
