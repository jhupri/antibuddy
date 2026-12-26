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
Pushed branches and development versions are not installable through the stable update checker. Update availability begins only after a stable GitHub release is published. Prepare `v0.1.4` only after the Windows-only feature PR passes CI.

## Scope
- Correct stale product documentation that still describes the removed left-sidebar dashboard or unsupported platforms.
- Explain automatic checks vs. manual one-click installation and restart/reopen.
- Add concise user-facing release notes for provider/model, Monitor, theme, sidebar, and Windows-only product scope.
- Verify locally, push a feature PR, wait for CI, merge, then publish the approved stable release.

## Safety
Never silently install updates. Do not publish a tag or stable artifact before PR/CI success. Keep existing supported install-channel and permission checks.


## Platform and distribution
AntiBuddy supports Windows x64. Windows 11 is supported; Windows 10 22H2 is best-effort and unsupported. Install from the Windows x64 GitHub Release ZIP or with `npx -y antibuddy@latest install`. Updates are checked hourly when enabled; checks never install. Installation remains user-initiated through **Update**, followed by restart/reopen guidance.
