# Nebulon architecture

This document explains *why* Nebulon is built the way it is. Read it before making structural changes.

## Goals that drove the design

1. **Light.** A small installer, low idle RAM, near-zero CPU when idle. People run this next to several Claude processes that are already heavy.
2. **Never lose the user's setup.** Names, groups and history must survive crashes, power loss and reboots.
3. **Cross-platform without per-OS forks.** One codebase for macOS, Windows and Linux.
4. **Sessions keep working when the UI isn't watching.** That covers background clusters, CLI-spawned sessions and the window during restore.

## Stack

| Layer | Choice | Rejected alternatives |
|---|---|---|
| App shell | **Tauri v2** (Rust + system webview) | Electron: ships Chromium, 100 MB+ installer, ~150 MB idle RAM. Wails (Go): smaller ecosystem for PTY and bundling. Native toolkits: three UIs to maintain. |
| PTY | **portable-pty** (from WezTerm) | node-pty would require Node in the backend. Raw ConPTY/openpty would mean rewriting a solved problem. |
| Terminal renderer | **xterm.js** (the VS Code terminal) | A custom renderer: years of work. |
| Frontend | **Vanilla TypeScript**, about 1.5k lines | React/Svelte: more dependencies and bundle size for a UI that is mostly a tree and a grid. |
| Persistence | **JSON + atomic rename**, append-only logs | SQLite: more binary size and migration work for about 10 KB of state. |
| IPC to the CLI | **localhost TCP + token**, newline-delimited JSON | HTTP server crate: extra dependency. Unix sockets / named pipes: two code paths. |

## Process model

```
nebulon (GUI)                                         one OS process
 ├─ main thread: Tauri event loop + webview
 ├─ nebulon-ticker: every 300 ms → flush scrollback, heuristic status, debounced save
 ├─ nebulon-control: accept loop (one short-lived thread per request)
 └─ per running session:
     ├─ pty-read-<id>: PTY → scrollback log → UI channel
     └─ pty-wait-<id>: child.wait() → on_exit (status, resume fallback)

claude / shell                                        child processes, one per session
 └─ hooks → `nebulon hook <Event>` (same binary, CLI mode, exits in ms)
```

Idle cost per session is two parked threads and a file handle. No polling of child processes and no timers per session.

## Data model (`model.rs`)

```
Workspace
 ├─ groups: [Group { id, name, collapsed, layout }]
 ├─ clusters: [Cluster { id, name, groupId?, collapsed, layout, model?, permissionMode?, effort? }]
 ├─ sessions: [SessionSpec { id, name, clusterId?, cwd, kind, role?, model?, permissionMode?,
 │                            effort?, claudeSessionId?, worktree?, initialPrompt?, wasRunning }]
 ├─ ui: { view: Session(id) | Cluster(id) | Group(id), sidebarWidth, sidebarHidden,
 │        changesOpen, changesWidth, notesOpen, notesWidth }
 ├─ settings: { claudeCommand, defaults, tokenSaver{enabled, roles}, permissionArgs, allowDangerous,
 │              restorePolicy, statusHooks, peerAwareness, … }
 └─ templates: [Template]
```

- Vector order is the display order. Ungrouped sessions have `clusterId = null`.
- Every struct is `#[serde(default)]`. Older files load with defaults, and newer fields are ignored by older builds.
- `normalize()` repairs dangling references after load: deleted clusters, an invalid view, duplicate ids.
- Runtime state (status, PIDs) is **not** persisted. It is rebuilt at launch.

## Side features

Each lives in its own module, reads or writes only its own folder under the data directory, and costs nothing while unused.

| Module | What it does | Data |
|---|---|---|
| `changes.rs` | Files each session edits (from `PostToolUse` hooks) plus uncommitted git changes in its folder; read-only diffs. Git runs with `--no-optional-locks`, no fsmonitor, no external diff/textconv. | `changes/<session>.json` |
| `skills.rs` | Shared skills loaded into every Claude session with `--plugin-dir`. Import from a folder, `.zip` (zip-slip and size guards), `.md`, or an https git link (shallow clone, no hooks/submodules/prompts, 3-minute limit). | `shared-skills/`, `import-tmp/` (deleted after use and at start) |
| `notes.rs` | Scratchpad notes, one Markdown file each, written atomically. | `notes/<id>.md`, `notes/.pinned` |
| `history.rs` | Lists Claude Code conversations in `<claude config>/projects/*/*.jsonl` (first and last 256 KB of each) so they can be adopted as sessions that `--resume`. Never writes there. A cheap timestamp-only poll notices conversations active outside Nebulon. | none |
| `updater.rs` | Finds the latest release from the `github.com/…/releases/latest` redirect (system `curl`; not the rate-limited API). To update, writes the embedded install script (pinned with `NEBULON_VERSION`, so it verifies `SHA256SUMS.txt`), starts a detached helper that waits for Nebulon to exit, installs and starts it again, then Nebulon exits. Only offered when this copy sits where the installer puts it. | `update/` (scripts, `update.log`, `pending`) |
| `side.rs` | "btw" side questions: `claude -p --resume <id> --fork-session --no-session-persistence` with read-only tools (`Read,Grep,Glob`), prompt on stdin, 5-minute limit. The session's own transcript is never written. | none |
| `osnotify.rs` | System notifications from the core's status events (not the page, which may be paused while minimised): needs input / finished (`Stop` hook only) / error, only while the window isn't focused or is minimised. Urgent ones request user attention; the icon badge counts them until the window is focused. | none |
| `browsers.rs` | Finds installed browsers per OS and Chromium profiles (from `Local State`); opens links with the chosen browser/profile by starting it directly (`--profile-directory=` validated, URL must be http/https), or the system default. | none (choice in settings) |
| `screen.rs` | Instant status from a Claude session's output, next to its hooks: terminal title spinner (working) / ✳ (ready), the permission box (needs approval), "Interrupted · What should Claude do instead?" (Esc fires no Stop hook). Matches visible text (cursor moves → spaces). | none |
| `responses.rs` | Claude's responses for "Copy response": reads the end (12 MB) of the session's transcript, groups assistant text between real prompts (skips tool calls, thinking, sidechains). Read-only. The UI writes Markdown as text/plain and `marked`-rendered HTML as text/html. | none |
| `dictation.rs` | Speech to text on the device: cpal reads the default microphone (own thread, mixed to mono, resampled to 16 kHz, 2-minute cap), whisper.cpp via whisper-rs transcribes (Metal on macOS; `audio_ctx` sized to the clip). Models are downloaded on request from the whisper.cpp Hugging Face repo and verified against pinned SHA-256s. | `models/` |
| `files.rs` | Ctrl/⌘+clicked file paths from terminal output: resolved against the session folder, must exist, opened in VS Code/Cursor (`-g file:line:col`) or the default app; executables are only revealed. Also writes text to a path picked in a save dialog. | none |
| `attachments.rs` | Pasted or dropped files (the webview has bytes, not paths) saved with a sanitised name; deleted after 7 days. | `attachments/` |

## Persistence protocol (`store.rs`, `scrollback.rs`)

**Workspace save:**
1. Write the full JSON to `workspace.json.tmp`, then `fsync`.
2. If the current `workspace.json` parses, copy it to `.bak` (fsync).
3. `rename(tmp, workspace.json)`. This is atomic on NTFS, APFS and ext4. Then fsync the directory on Unix.

A crash at any step leaves either the old or the new file complete. **Load** tries main → bak → tmp. A file that fails to parse is renamed `*.corrupt-<ts>`, never overwritten.

Saves are debounced. Mutations set a dirty flag and the ticker saves at most every 300 ms. The app also saves on exit.

**Scrollback:** raw PTY bytes are appended to `scrollback/<id>.log` through a 64 KB buffer that is flushed every 300 ms. Because the file is append-only, a crash can truncate only the tail. At the cap (4 MB by default) the log is compacted to its newest half, cut at a line boundary, via tmp + rename. On attach, the last 2 MB are replayed into xterm. That is the "visible history" after a restart.

## Session lifecycle (`core.rs`)

```
create → (start) → Starting → Working ⇄ Idle / Waiting → Exited | Errored
                         ↑                    stop → Stopped
                         └── resume fallback (once) ←── resumed && exit≠0 && <8s
```

Starting a Claude session:
1. Resolve model, effort and mode (see *Routing* below).
2. If `claudeSessionId` exists **and** its transcript exists (`~/.claude/projects/<encoded cwd>/<id>.jsonl`, with a scan of all project folders as fallback), use `--resume <id>`. Otherwise generate a UUID and pass `--session-id <uuid>`, so the conversation id is known before Claude writes anything. This is what makes resume after a crash deterministic.
3. Add `--model`, `--effort`, the mode flags, `--name`, `--settings <hooks file>`, `--append-system-prompt <peer info>` and any extra args.
4. Spawn in a PTY with `NEBULON_SESSION_ID`, `NEBULON_PORT`, `NEBULON_TOKEN` and an extended `PATH`. Remove `CLAUDECODE` so that a Nebulon launched from inside Claude Code doesn't make its children think they are nested.
5. Write a banner and notes into the log, so the reason for a fresh start is visible and persisted.

`wasRunning` is set on start and cleared when the process exits naturally or the user stops it. It is **not** cleared during app shutdown, so the next launch knows which sessions to restore.

### Status

- **Hooks (exact).** `SessionStart` → idle (and the real `session_id` is captured, which covers `/clear` creating a new conversation). `UserPromptSubmit`/`PostToolUse` → working. `Notification` → waiting, unless the type is `idle_prompt`. `Stop` → idle.
- **Heuristic (fallback, and for shells).** Output in the last 1.5 s → working, otherwise idle. It is used until the first hook arrives.

The UI marks a session as needing attention when it turns *waiting*, *errored*, or *working → idle* while it isn't visible.

## Routing (`claude.rs::resolve`)

```
model / effort:  session  ›  role route (only if tokenSaver.enabled)  ›  cluster  ›  defaults  ›  Claude default
permission mode: session  ›  cluster  ›  defaults
```

Each resolved value carries its source (`session`, `role:tester`, `cluster`, `default`, `claude`), and the UI shows it. You never have to guess why a session is on Haiku.

## Safety controls for skip-permissions

| Control | Where |
|---|---|
| Locked until `settings.allowDangerous` | `Core::check_dangerous` (backend-enforced, not just UI) |
| Refused when running as root | `check_dangerous`, mirrors Claude Code |
| Typed "skip" confirmation per session | UI |
| Red pane border, striped header, ⚠ chip | UI |
| Paused after reboot by default (`restorePolicy: skipDangerous`) | `Core::restore` |
| No privilege escalation through `nebulon spawn` | `control.rs::spawn` (only a skip-permissions session may spawn one) |
| Flags editable | `settings.permissionArgs` |

## Conflict detection (`conflict.rs`)

Two Claude sessions overlap when they share a git worktree root (`git rev-parse --show-toplevel`, cached per folder), or, outside git, when one folder contains the other. Paths are canonicalized: symlinks are resolved, the `\\?\` prefix is stripped, and case is folded on Windows and macOS. The fix is **isolation**: `git worktree add -b nebulon/<slug> <repo>/.nebulon/worktrees/<slug>`, keeping the same subfolder. `.nebulon/` is added to `.git/info/exclude`, which is local-only, so no tracked file changes.

## Control plane (`control.rs`, `cli.rs`)

- The app listens on `127.0.0.1:0` (random port) and writes `{port, token, pid}` to `control.json` in the private data dir. Children get the port and token through environment variables.
- Protocol: one JSON object per line → one JSON response, `{ok, data|error}`. Every request carries a token, compared in constant time.
- Commands: `ping, hook, list, status, read, send (raw|paste), start, stop, restart, spawn`.
- `read` renders the log tail through a `vt100` emulator. Claude's TUI redraws collapse into what a human saw, instead of the noise you get from stripping ANSI codes with a regex.
- `send` uses bracketed paste for multi-line text, then sends Enter 150 ms later.
- The CLI is the GUI binary: `main.rs` dispatches known subcommands before starting Tauri. On Windows release builds (GUI subsystem) it calls `AttachConsole` for interactive use. Pipes work either way.

## Platform specifics (`platform.rs`)

- **PATH:** the exe dir, then the login shell's `PATH` (`$SHELL -lic`, 4 s timeout, unix only), then the current `PATH`, then common install dirs (`~/.local/bin`, Homebrew, npm-global, bun, volta, `%APPDATA%\npm`).
- **Windows shims:** `.cmd`/`.bat`/`.ps1` run through PowerShell with single-quoted literal arguments. `cmd /c` quoting breaks on spaces and quotes.
- **ConPTY:** it sends `ESC[6n` once at startup and blocks until it gets an answer. The reader thread answers it with the post-banner row and strips the query, so sessions run headless. Later queries pass through to xterm.js. The Windows banner starts on a fresh page so that ConPTY's absolute-coordinate repaints can't overwrite replayed history.
- **Single instance:** `tauri-plugin-single-instance` focuses the existing window instead of starting a second instance.

## Testing

- **Unit:** store crash scenarios, scrollback compaction, routing precedence, transcript lookup, path canonicalization, worktree creation, shim quoting.
- **Integration (headless, real PTYs):** history persists across a core restart; control-server auth, send/read, hooks → status, spawn escalation refused, forward; dangerous-mode guard; failed `--resume` → fresh fallback using a fake `claude` script that records its argv.

Run all of them with `npm test` or `cargo test --manifest-path src-tauri/Cargo.toml`.
