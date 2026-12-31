# Changelog

All notable changes are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versioning: [SemVer](https://semver.org/).

## [Unreleased]

## [0.2.11] - 2027-01-01

### Added
- Speech to text, fully on your computer. Click the mic on a session (or press Ctrl+Shift+D / ⌘⇧D) and talk; click again or press Done when you're finished, and the words go into the prompt for you to check. Nothing is sent until you press Enter, and Esc cancels. It uses the open-source Whisper model running inside Nebulon (on the GPU with Apple chips); no audio or text leaves your computer. The first time, pick a model to download once (Tiny 78 MB, Base 60 MB or Small 190 MB, each checked against its published checksum). Change the model or language in Settings → Voice.
- macOS asks once for microphone access; allow it for Nebulon.

## [0.2.10] - 2026-12-19

Same app as 0.2.9, which couldn't be published: GitHub refuses to create a release from a commit whose workflow files differ from the latest commit on `main`, and a CI change had landed on `main` right after 0.2.9 was tagged. See 0.2.9 for what's new.

## [0.2.9] - 2026-12-19

### Added
- Ctrl+click (⌘+click on macOS) a file path in a session, such as `src/app.ts:42`, to open it in your editor at that line. Paths are underlined when they exist in the session's folder. Uses VS Code or Cursor when installed, or the file's default app; choose in Settings → Links → File paths in output. Scripts and programs are only shown in the file manager, never run.
- Clear the screen with ⌘K on macOS, Ctrl+Alt+K elsewhere (plain Ctrl+K stays "delete to end of line" for shells and Claude).
- Save a session's output to a text file, and export a Claude conversation (your prompts and Claude's answers) as Markdown, from the session menu.
- Settings → General → Behavior: lines kept for scrolling back per terminal (was fixed at 10,000), and GPU drawing on/off.

### Changed
- Terminals are drawn with the GPU (WebGL), which keeps big outputs smooth; Nebulon falls back to normal drawing when WebGL isn't available.
- Emoji and other wide characters take the right width, so lines with ✅ or 👍 no longer shift.

### Fixed
- Windows: opening a file with its default app did nothing when that app came from the Microsoft Store (such as Windows 11 Notepad). This also affected "Open" in the Changes panel.

## [0.2.8] - 2026-12-19

### Added
- Shift+Enter adds a new line instead of sending, like iTerm2 set up for Claude Code: write several lines, then press Enter to send them together. Works in Claude's prompt (any system), in PowerShell on Windows, and in zsh / fish on macOS and Linux. Turn it off in Settings → General → Behavior.

## [0.2.7] - 2026-12-18

### Added
- Plain terminals are easy to open: the New session dialog starts with a clear choice between **Claude Code** and **Terminal**, with a field to pick the shell (bash, zsh, pwsh, cmd…). There is also a terminal button in the sidebar header, **New terminal** on the welcome screen, and **Ctrl+Shift+T / ⌘⇧T**, which opens a terminal in the focused session's folder.
- Terminals are saved like Claude sessions: after a restart they come back in the same folder with the same shell and their earlier output.

### Changed
- "Open shell here" is now "Open terminal here".

## [0.2.6] - 2026-12-17

### Fixed
- The usage button opened Claude's usage panel but a second click didn't close it (seen on macOS). Closing depended on recognising the panel from a copy of the screen kept in the background. Nebulon now remembers that it opened the panel (until you type) and checks what the terminal actually shows, so the second click closes it. Moving the mouse over the terminal doesn't reset this; pressing Esc yourself does, so the next click opens it again.

## [0.2.5] - 2026-12-17

### Added
- Click to move the cursor. Clicking on the line you're typing moves the cursor there, in shells and in Claude's prompt (Claude's full-screen mode already did this itself; now it works everywhere). Clicking past the end goes to the end; clicks on other lines don't move it. Turn it off in Settings → General → Behavior.

## [0.2.4] - 2026-12-17

### Added
- Find in a session with Ctrl+F (⌘F on macOS). Every match is highlighted, the bar shows "3 of 12", Enter / Shift+Enter (or ↓ / ↑) move between matches, "Aa" matches case, Esc closes.
- Claude sessions also have "Whole conversation": it searches every prompt and response in the session, not just what is on screen (in Claude's full-screen mode the terminal only holds the current screen). Click a result to read the whole response with the matches highlighted, and copy it.

## [0.2.3] - 2026-12-17

### Added
- Settings → General → Copying, both off by default:
  - **Copy on select**: selecting text in a shell copies it right away.
  - **Auto-copy Claude's answers**: when Claude finishes, its answer goes to the clipboard with formatting (like the copy button), also while Nebulon is in the background or minimised.

### Fixed
- Dragging to select text in a Claude session never reached the clipboard. Claude selects and copies by itself (it sends the text with the terminal "set clipboard" code, OSC 52), which Nebulon ignored. Nebulon now copies it. Programs can only write the clipboard this way, never read it.
- macOS: holding Option (or Shift) while dragging now selects text natively even when a program uses the mouse.

## [0.2.2] - 2026-12-17

### Added
- Copy Claude's responses with their formatting. The copy button on a Claude session (or Ctrl+Alt+C / ⌘⌥C) copies the last response exactly as Claude wrote it, taken from the conversation file rather than the screen, so headings, lists, tables and code blocks survive. Pasting into Docs, Notion or email keeps the formatting; editors, Slack and GitHub get Markdown. Right-click the button (or the session menu → "Copy a response…") to pick an older response, or copy as plain text.

## [0.2.1] - 2026-12-17

### Fixed
- Clicking a link that Claude printed did nothing. Claude Code prints real terminal hyperlinks, and the terminal's default for those asked in a hidden dialog and then tried to open a window, which Nebulon blocks. They now open like any other link, in your chosen browser and profile.

### Changed
- Links have their own tab in Settings → Links, with two choices: links in sessions (the browser and profile you picked; asks once) and Nebulon's own links such as What's new and GitHub (system default browser, or the same as sessions). Nebulon's own links never ask.

## [0.2.0] - 2026-12-17

A milestone release grouping the 0.1.x updates, plus one fix.

### Fixed
- "Check for updates" failed with "couldn't reach GitHub … error 403". It used the GitHub API, which allows only 60 requests an hour per internet connection (shared with every other app on it). Nebulon and the install scripts now use github.com's normal release links and the release's own checksum file instead, which have no such limit.

### Highlights since 0.1.4
- **Update from inside the app**, keeping your sessions.
- **Notifications**: system notifications (Notification Center on macOS) and a Dock badge when a session needs your approval, finishes or fails while Nebulon is in the background. Choose which in Settings → Notifications. Nothing leaves your computer.
- **Accurate, instant status**: working / needs approval / ready follow Claude's own screen, including after Esc.
- **Attach files**: paperclip, drag and drop, or paste a screenshot.
- **Side questions (btw)** without adding to the session's conversation.
- **Links open where you want**: pick the browser and Chrome/Edge/Brave profile once.
- **Sidebar**: select several sessions, drag to move or delete, delete groups with their contents.
- **Import** Claude Code conversations by pasting a `claude --resume` command.
- **Fixes**: scrolling that jumped to the top or got stuck, slow paste on macOS, dragging on Windows, files left behind by deleted sessions.

## [0.1.12] - 2026-12-17

### Added
- Choose which events alert you: Settings → Notifications has "Claude needs your approval or an answer", "Claude finished" and "A session stopped with an error", plus "Also notify outside Nebulon" (moved from Integration). Applies to in-app alerts and system notifications.
- "Needs your approval" is detected the moment the permission box appears (about 6 seconds sooner than before), and the alert says "needs your approval".

### Changed
- Settings → About redesigned: version and "Check for updates" in a header card, data folder and diagnostics log with Copy and Open, links to GitHub, what's new and reporting a problem.

### Fixed
- A session stayed "working" after you interrupted Claude with Esc. Nebulon now reads Claude's own status from its terminal title (spinner while working, ✳ when waiting) and its "Interrupted" message, so the status changes right away.
- Working / ready status updated with a delay. It now follows Claude's terminal title instantly instead of waiting for hook processes.

## [0.1.11] - 2026-12-17

### Added
- Choose the browser for links. The first time you click a link in a terminal, Nebulon asks which browser to use, listing each Chrome, Edge, Brave or Vivaldi profile by name and email, plus Firefox, Safari, Arc and the system default. Every link after that opens there. Change it in Settings → General → Open links with. Browsers and profiles are found locally (each browser's own `Local State` file); nothing is sent anywhere.

## [0.1.10] - 2026-12-16

### Added
- System notifications. When Nebulon isn't in front (another app is, or its window is minimised), you get a macOS / Windows / Linux notification when a session needs your input, finishes, or stops with an error. Urgent ones also bounce the Dock icon (flash the taskbar on Windows), and the icon shows how many sessions are waiting until you come back. Turn it off in Settings → Integration → System notifications. On macOS, allow Nebulon when it first asks.

### Fixed
- In-app alerts didn't appear for sessions in view when another app was in front on Windows (the webview kept reporting focus). Nebulon now uses the window's real focus.
- No more "finished" alert when a session merely resumed at start-up.

## [0.1.9] - 2026-12-16

### Fixed
- Scrolling jumped to the top. After a terminal moved between layouts (for example after importing a session, or switching between a cluster and a single session), the next wheel scroll started from the top of the history. The scroll position is now put back after every move.
- Output couldn't be scrolled until the next prompt. Claude Code often turns on mouse tracking while still on the normal screen, so the wheel went to Claude instead of scrolling the history. On the normal screen the wheel now always scrolls the history; in Claude's full-screen mode Claude still gets it and scrolls itself.
- Pasting was slow on macOS. Cmd+V read the clipboard from script, which makes macOS stop and ask for permission first. It now uses the normal paste, which is instant; pasted screenshots still become attachments.

## [0.1.8] - 2026-12-13

### Added
- Attach files to a Claude session: click the paperclip in its header to pick files, drop files onto its terminal, or paste a screenshot with Ctrl+V. The paths are typed into the prompt and Claude Code attaches images as images. Pasted and dropped files are kept in the data folder for a week.
- Side questions ("btw"): Ctrl+Shift+Y, or the chat icon on a session, opens a side panel to ask about the session without interrupting it. Claude sees the session's conversation and can read its files, but the question is never added to the session: it runs as a throwaway fork that isn't saved, with read-only tools.

## [0.1.7] - 2026-12-13

### Added
- Update from inside the app. Nebulon checks GitHub for a newer version at start and twice a day; the status bar then shows "Update to x.y.z". Clicking it shows what's new and, if you agree, Nebulon closes, installs the new version (same checksum-verified installer as the install command, pinned to that version) and opens again with your sessions. Check by hand from the version number in the status bar, Settings → About, or the command palette. Copies not installed by the installer get the download page instead.
- Drag sessions, clusters and groups onto the trash area that appears at the bottom of the sidebar while dragging to delete them. For clusters and groups you choose whether to keep what's inside.
- Dragging one of several selected sessions moves all of them.
- "Delete group and everything in it…" in the group menu.

### Fixed
- Dragging in the sidebar did nothing on Windows: the window took every drag for file drops. Moving sessions and clusters by dragging now works there too.

## [0.1.6] - 2026-12-13

### Added
- Import a conversation by pasting its command: put `claude --resume <id>` (or just the id) in the box at the top of the importer and it opens as a session right away. Options in the command are kept: `--dangerously-skip-permissions`, `--permission-mode`, `--model` and `--effort`. Skip-permissions still needs to be unlocked and confirmed.
- Select several sessions in the sidebar with Ctrl+click (Cmd+click on macOS) or Shift+click, then delete, start, stop or move them together from the bar at the bottom of the sidebar or the right-click menu. Esc clears the selection.
- In the importer, project folders fold and unfold, with Collapse all / Expand all. With many conversations only the most recent folder starts open. Search also matches conversation ids.

## [0.1.5] - 2026-12-13

### Fixed
- Deleting a session now always removes its saved terminal history, even if it never ran since Nebulon started. At startup, history and change lists left by deleted sessions (or a crash) are cleaned up; this only happens when the workspace file loaded normally, so a recovered workspace never loses history.

## [0.1.4] - 2026-12-13

### Added
- Import Claude Code conversations at any time, not just from the start screen: a button in the sidebar header, `Ctrl+Shift+H`, and the command palette.
- While Nebulon runs it notices Claude Code being used outside it (another terminal, an editor) and shows "N Claude outside · Import" in the status bar. Only file timestamps are checked, once every 45 seconds.

## [0.1.3] - 2026-12-12

### Added
- **Import your Claude Code conversations** (`Ctrl+Shift+H`, the start screen, or *New session*): lists every conversation Claude Code has on this computer (from terminals, editors, anywhere), grouped by project folder with its title, last prompt, branch and age. Pick any and each becomes a Nebulon session that resumes it (`claude --resume`) with its full history, optionally one group per folder and started right away. Conversations already in Nebulon, or whose folder is gone, are set aside; ones changed in the last few minutes are flagged as possibly still open elsewhere. Transcripts are only read, never modified, and sessions can't attach to conversations through the `nebulon` CLI.
- **Live file changes** (`Ctrl+Shift+E`, or *Changes* in the status bar): a side panel listing the files each visible session changes, the moment Claude edits them, with status (new / modified / deleted) and +/- line counts from git. Other uncommitted changes in the folder (for example from shell commands) are listed separately. Click a file for a read-only, colored diff that updates live; open it in your default app or show it in its folder. Pane headers show a file count. The list survives restarts.
- Executables (`.exe`, `.bat`, `.ps1`, `.sh`, …) are never opened from the panel, only shown in their folder. Only files inside a session's folder, its repository, or files it edited can be viewed.
- Git is run read-only for this (no index lock, no fsmonitor, no external diff tools), so it never interferes with Claude's own git use.
- **Import skills from anywhere** (Settings → Skills → *Import…*): a folder holding one skill or a whole collection, a `.zip`, a `SKILL.md` or any `.md` file, or a GitHub link (a repository or a folder inside one, e.g. `https://github.com/anthropics/skills/tree/main/skills/pdf`). Nebulon lists the skills it finds and imports only the ones you tick, flagging any that already exist.
- Zip files are unpacked safely (entries that try to escape the folder are skipped, size and file count are capped); links are fetched with a shallow `git clone` over https only, with no submodules, hooks or prompts, and a 3-minute limit. Temporary files are deleted afterwards.
- **Notes** (`Ctrl+Shift+O`, or *Notes* in the status bar): a scratchpad panel independent of sessions. Write anything while you work; notes save as you type, can be searched and pinned, and are plain Markdown files in Nebulon's data folder (*Open notes folder*).

## [0.1.2] - 2026-12-12

### Added
- **Shared skills** (Settings → Skills): one set of Claude Code skills loaded into every Claude session Nebulon starts, whatever account, Claude folder or project the session uses. Create and edit skills in the app, import a skill folder, or copy in your personal skills from `~/.claude/skills`. Use one as `/nebulon:<name>`, or let Claude pick it. After a change, Nebulon offers to restart idle sessions so they load it (each resumes its conversation).

### Fixed
- Pressing Esc in a dialog opened on top of Settings closed Settings too; now only the top dialog closes.
- macOS release builds: optional signing secrets are only passed when set, and the Intel build no longer waits on retired runners.

## [0.1.1] - 2026-12-12

### Added
- One-command install: `install.ps1` (Windows) and `install.sh` (macOS/Linux) download the latest release, verify its SHA-256 checksum and install it with the `nebulon` command on PATH.
- Releases now include `SHA256SUMS.txt` and are published automatically once every platform is built.
- **Groups**: named folders in the sidebar for a piece of work. A group holds sessions directly (no cluster needed) and clusters. Click a group to see all its sessions side by side; drag sessions and clusters in or out; right-click for rename, layout, start/stop all.
- "Put in" picker in the session dialogs to place a session at the top level, in a group, or in a cluster.
- A copy of Nebulon started with its own `NEBULON_DATA_DIR` can run alongside the main one.
- Click a pane's model chip to switch that session's model: Nebulon restarts Claude with `--model` and resumes the same conversation. It never edits your global Claude settings (Claude's own `/model` saves the choice as your default).
- Default-model switcher in the status bar.
- Pane buttons for `/usage` and a Claude menu (`/usage`, `/context`, `/status`, `/compact`), also in the session's right-click menu.
- Model picker (Opus, Sonnet, Haiku, Opus plan, Custom…) in every form instead of a free-text box.

### Security
- Each session now gets its own control token, and the server identifies callers by token. Previously a session could claim to be another session, or start a skip-permissions or shell peer by joining a cluster set to skip-permissions.
- Sessions can no longer type into, restart, stop or start more powerful sessions, answer another session's permission prompts, or report status for other sessions.
- The initial prompt is passed after `--` and option values as `--flag=value`, so a prompt such as `--dangerously-skip-permissions` stays text. Model and effort values are validated.
- On Windows, typographic quotes (’ ‘) are escaped when `claude` runs through PowerShell (npm installs), closing a command-injection hole.
- The data folder is private (0700) on Linux/macOS, and `control.json` is deleted on exit. The control server limits concurrent connections and request size.
- Terminal links open in the system browser (http/https only) instead of an in-app window.
- Template folders and history file names can't point outside their base folder.
- CI and release workflows: actions pinned to commit SHAs, read-only token by default.

### Fixed
- Menus and submenus stay inside the window: submenus open to the left near the right edge, long menus scroll, and arrow keys/Enter/Esc work in menus.
- The button or row that opened a menu stays highlighted while it is open; clicking it again closes the menu.
- The Usage button toggles: a second click closes Claude's usage panel. Usage and Claude commands put keyboard focus in the terminal.
- The focused pane is clearly marked (accent border and header), and the sidebar follows it. Clicking a session in the sidebar while its group or cluster is on screen focuses that pane instead of leaving the view; double-click opens it alone.
- Pane headers and the sidebar no longer rebuild on every status update, so hover and open states, rename fields and clicks are not lost.
- The cluster/group title bar and the status bar adapt to narrow windows instead of overflowing.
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
