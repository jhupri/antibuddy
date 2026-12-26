# AntiBuddy Windows Product Documentation Cutover

## Goal
Document the approved Windows-only product position without changing implementation, workflows, packaging scripts, manifests, or publishing a release.

## Product contract
- Windows x64 only. Windows 11 supported; Windows 10 22H2 best-effort and unsupported.
- Keep the Windows x64 GitHub Release ZIP and npm/npx installation paths; retire PyPI/uvx claims.
- Remove macOS/Linux support and installation claims from user-facing docs/site.
- Update checks may run hourly when enabled but never install automatically. One-click installation remains user initiated and includes restart/reopen guidance.
- Remove stale left-sidebar full-screen dashboard copy.
- Do not claim a release has shipped.

## Documentation scope
`README.md`, `README.zh-CN.md`, `plugin/README.md`, `plugin/skills/antibuddy/SKILL.md`, `docs/site/**` (including version display script), `docs/design/release-pipeline.md`, `docs/design/update-and-release.md`, and this plan. Update `docs/README.md` links/descriptions. Historical changelog entries remain untouched.

## Verification
Check scoped docs/site for remaining PyPI/uvx and macOS/Linux product claims, verify update language and install paths, and check changed local links. No CI, release, commit, push, or publish actions are part of this documentation task.
