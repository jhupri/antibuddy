---
status: canonical
last_verified: 2026-12-26
summary: Windows x64 GitHub Release ZIP and npm publication flow.
read_when: Updating supported release artifacts or release documentation.
---

# Release Pipeline (Windows x64 GitHub Releases & npm)

AntiBuddy product distribution is Windows x64 only. Windows 11 is supported; Windows 10 22H2 is best-effort and unsupported. User-facing installation is available through the Windows x64 ZIP attached to GitHub Releases or the npm package (`npx -y antibuddy@latest install`). PyPI/uvx and macOS/Linux product artifacts are retired. This documentation does not imply that a planned release has shipped.

## Release contract

- Release assets are the Windows x64 ZIP and its checksum metadata, published with a stable GitHub Release.
- npm publishes the `@antibuddy/win32-x64` platform package before the `antibuddy` meta package so the npm install command resolves to a ready Windows binary.
- Release versions remain synchronized across the repository’s required manifests. Development versions (`X.Y.Z-dev.N`) must not publish stable artifacts.
- Release jobs are idempotent and fail closed when required artifact publication or verification fails.
- No PyPI project, Python package, `uvx` command, macOS archive, or Linux archive is part of the supported product distribution.

## Update behavior

The running app checks for published stable GitHub releases hourly when auto-check is enabled. A check never installs an update. The user initiates installation by choosing **Update**; the existing installer channel is used, and the user is guided to restart/reopen Antigravity. The Windows ZIP and npm/npx remain supported install channels.

## Cutting a release

Use the repository release runbook and workflow for the exact versioning and verification commands. A release must not be described as shipped until its release workflow succeeds and the stable GitHub Release is published. This document describes the Windows-only product contract, not the status of any pending release.
