# Changelog

All notable changes are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versioning: [SemVer](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-12

### Added
- Clusters and ungrouped sessions with exact custom names, inline rename, drag & drop, side-by-side cluster view (columns / rows / grid).
- Reboot-proof persistence: atomic workspace saves with backup, append-only scrollback, Claude conversation resume with fallback to a fresh conversation.
- Model & effort routing per session, cluster or role (token saver, toggleable).
- Normal / Auto / Skip-permissions modes with backend-enforced safety controls.
- Exact status via Claude Code hooks; attention highlighting and toasts.
- `nebulon` CLI for session-to-session coordination: `list`, `read`, `send`, `keys`, `wait`, `spawn`, `status`, `start/stop/restart`.
- Output forwarding and cluster broadcast; workspace templates; git worktree isolation and overlap warnings.
- Fully configurable UI: 6 themes, custom accent, density, fonts, cursor, sidebar side, pane chips, status bar, custom CSS, rebindable shortcuts, command palette.
- Diagnostics log with panic capture.
- Cross-platform installers via GitHub Actions (dmg, msi/nsis, deb, rpm, AppImage).
