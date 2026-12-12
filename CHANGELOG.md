# Changelog

All notable changes are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versioning: [SemVer](https://semver.org/).

## [Unreleased]

### Added
- **Groups**: named folders in the sidebar for a piece of work. A group holds sessions directly (no cluster needed) and clusters. Click a group to see all its sessions side by side; drag sessions and clusters in or out; right-click for rename, layout, start/stop all.
- "Put in" picker in the session dialogs to place a session at the top level, in a group, or in a cluster.
- A copy of Nebulon started with its own `NEBULON_DATA_DIR` can run alongside the main one.
- Click a pane's model chip to switch that session's model: Nebulon restarts Claude with `--model` and resumes the same conversation. It never edits your global Claude settings (Claude's own `/model` saves the choice as your default).
- Default-model switcher in the status bar.
- Pane buttons for `/usage` and a Claude menu (`/usage`, `/context`, `/status`, `/compact`), also in the session's right-click menu.
- Model picker (Opus, Sonnet, Haiku, Opus plan, Custom…) in every form instead of a free-text box.

### Fixed
- Uneven spacing in the New session and Session settings dialogs; inputs and selects now share one height; permission cards sit in a 2×2 grid.
- The model chip stays visible in narrow cluster panes; secondary pane buttons move to the ⋯ menu instead of being clipped.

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
