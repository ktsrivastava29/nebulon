<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="112" alt="Nebulon logo" />
</p>

<h1 align="center">Nebulon</h1>

<p align="center">
  <b>A lightweight desktop orchestrator for running many Claude Code sessions in parallel.</b><br/>
  Clustered workspaces · reboot-proof persistence · model routing · permission control · session-to-session coordination
</p>

<p align="center">
  macOS · Windows · Linux &nbsp;|&nbsp; ~2 MB installer · ~8 MB binary &nbsp;|&nbsp; MIT
</p>

---

<p align="center">
  <img src="docs/screenshots/cluster.png" alt="A Shop API cluster: builder, tester and reviewer Claude sessions side by side, with the live Changes panel listing the files each one edited" width="900" />
</p>

<table>
  <tr>
    <td><img src="docs/screenshots/diff.png" alt="Read-only diff of a file Claude changed" /></td>
    <td><img src="docs/screenshots/notes.png" alt="Notes panel beside the sessions" /></td>
    <td><img src="docs/screenshots/import.png" alt="Importing Claude Code conversations started in a terminal" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Live diff of Claude's edits</sub></td>
    <td align="center"><sub>Notes while you work</sub></td>
    <td align="center"><sub>Bring in conversations from your terminal</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/skills.png" alt="Shared skills with import from a folder, zip or GitHub link" /></td>
    <td><img src="docs/screenshots/routing.png" alt="Token saver: per-role model and effort routing" /></td>
    <td><img src="docs/screenshots/templates.png" alt="Workspace templates" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Shared skills, importable</sub></td>
    <td align="center"><sub>Model routing by role</sub></td>
    <td align="center"><sub>Workspace templates</sub></td>
  </tr>
</table>

## Why Nebulon?

Running Claude Code in five terminal tabs works until it doesn't. You lose track of which tab is waiting for a permission prompt. A laptop restart wipes your layout. Your "tester" session runs on the same expensive model as your "architect". Two sessions quietly edit the same files.

Nebulon is a terminal multiplexer built for that workflow:

- **Groups.** Named folders for your work: keep related sessions (and clusters) together under a task name, collapse them, and click a group to see all of its sessions side by side.
- **Clusters.** Group sessions (builder + tester, architect + squad) into collapsible clusters. Watch a whole cluster side by side, or focus on one session. Names are yours and stay exactly as you typed them.
- **Reboot-proof.** Clusters, names, folders, layout and scrollback survive a crash, a power loss or a reboot. Claude conversations resume through `claude --resume`. If a conversation can't be resumed, Nebulon starts a fresh one in the same tab and keeps the old history above it.
- **Token saver.** Pick the model and effort per session, per cluster or **by role**. For example: `architect → opus/high`, `tester → haiku/low`. You can turn it on or off, edit every route, and each pane shows where its model came from (`haiku · role:tester`). Click a pane's model chip to switch it: the session restarts on the new model and resumes the same conversation. Change the default model from the status bar.
- **Permission control.** Each session runs in **Normal**, **Auto** or **Skip-permissions** mode. Skip-permissions is locked until you unlock it in Settings, needs a typed confirmation, gets a red border, is refused when Nebulon runs as root, and stays paused after a reboot by default.
- **Live status.** Claude Code hooks report state exactly, so Nebulon doesn't have to guess from screen output: 🔵 working · 🟠 needs you · 🟢 ready · 🔴 error. Sessions that need you are highlighted even when they're off-screen.
- **Full Claude Code in every pane.** Each pane is the real interactive `claude` TUI, so slash commands, `/usage`, `/context` and everything else work as usual. Usage and Claude-command buttons sit in each pane header.
- **Live file changes.** Press `Ctrl+Shift+E` (or click *Changes* in the status bar) to see which files each session is changing, as it happens: new, modified or deleted, with +/- line counts. Click a file for a read-only diff, or open it in your own editor. Changes made by shell commands show up too (from git). No editor is bundled, so the app stays small.
- **Shared skills.** Write a skill once (Settings → Skills) and every Claude session gets it, whichever account, Claude folder or project it uses. Import skills from a folder (one or a whole collection), a `.zip`, a `.md` file or a GitHub link such as `https://github.com/anthropics/skills`, picking which ones you want, or copy in your personal `~/.claude/skills`. Run one with `/nebulon:<name>`, or let Claude pick it.
- **Bring your existing Claude conversations.** Already using Claude Code in a terminal or an editor? Press `Ctrl+Shift+H` (or the import button in the sidebar header). If Claude is started somewhere else while Nebulon runs, the status bar shows *Claude outside · Import*. You see every Claude Code conversation on your computer, grouped by project folder with its title and last prompt. Pick the ones you want and each becomes a Nebulon session that resumes it with its full history. Have a `claude --resume <id>` command at hand? Paste it at the top of the importer to open that conversation directly, with its options. Nothing is copied or changed; Nebulon only reads Claude Code's own records.
- **Notes.** Press `Ctrl+Shift+O` (or click *Notes* in the status bar) for a scratchpad beside your terminals: jot down whatever comes to mind while you work, without opening another app. Notes are saved as you type, searchable, pinnable, and kept as plain `.md` files you can open anywhere.
- **Attach files.** Click the paperclip on a Claude session to pick files, drop files onto its terminal, or paste a screenshot with `Ctrl+V`. Their paths go into the prompt and images arrive as images (`[Image #1]`).
- **Speak instead of typing.** Click the mic on a session (Ctrl+Shift+D) and talk; the words go into the prompt for you to check. Speech is turned into text on your computer with Whisper, never sent anywhere.
- **Plain terminals too.** Next to Claude sessions, open a normal terminal (bash, zsh, PowerShell…) with the terminal button or Ctrl+Shift+T. Terminals are saved and come back after a restart, in the same folder, with their output.
- **Copy responses with formatting.** The copy button on a Claude session (Ctrl+Alt+C) copies Claude's last answer as written: Docs, Notion and email keep headings, lists and code; editors and Slack get Markdown. Right-click it for older answers or plain text. Optional in *Settings → General → Copying*: copy on select, and auto-copy every answer when Claude finishes.
- **Find (Ctrl+F / ⌘F).** Search a session with every match highlighted. In Claude sessions, *Whole conversation* searches every prompt and response, even ones no longer on screen.
- **Side questions (btw).** Press `Ctrl+Shift+Y` (or the chat icon on a session) to open a side panel and ask about what the session is doing, without interrupting it. Claude sees the session's conversation and can read its files, but the question is never added to the session and nothing is edited (a throwaway, read-only fork that isn't saved).
- **System notifications.** When Nebulon is in the background or minimised, a session that needs your input, finishes or fails shows a macOS / Windows / Linux notification, and the Dock/taskbar icon shows how many are waiting. Settings → Integration to turn off.
- **Links open where you want.** The first link you click asks which browser and which Chrome/Edge/Brave profile to use; after that every link opens there. Change it in Settings → Links.
- **Sessions that cooperate.** Every session can run the `nebulon` CLI. A tester Claude can `nebulon read builder`, `nebulon send builder "3 tests fail: …"`, `nebulon wait builder --until idle` or `nebulon spawn --role tester`. In the UI you can forward output, broadcast to a cluster, or send a selection to another session.
- **Conflict guard.** Nebulon warns when two Claude sessions can edit the same files: same git worktree, or nested folders. One click can put a session in its **own git worktree** on its own branch instead.
- **Templates.** Start from blueprints like *Builder + Tester* or *Architect + 2 isolated Builders + Reviewer*, or save any cluster as your own template.

## Install

**Before you start:** install [Claude Code](https://docs.anthropic.com/en/docs/claude-code) and check it works by running `claude` in a terminal. Nebulon runs Claude Code for you; it doesn't replace it.

### The easy way: one command (recommended)

It downloads the latest release, checks its SHA-256 checksum, installs it and adds the `nebulon` command. No admin rights needed on Windows or macOS, and no security warnings to click through.

**Windows**
1. Press the Start button, type **PowerShell** and open it.
2. Paste this and press Enter:

```powershell
irm https://raw.githubusercontent.com/ktsrivastava29/nebulon/main/scripts/install.ps1 | iex
```

3. Open **Nebulon** from the Start menu.

**macOS**
1. Press ⌘ Space, type **Terminal** and open it.
2. Paste this and press Enter:

```sh
curl -fsSL https://raw.githubusercontent.com/ktsrivastava29/nebulon/main/scripts/install.sh | sh
```

3. Open **Nebulon** from Applications or Launchpad.

**Linux:** the same command as macOS, in any terminal. It installs the `.deb` (Ubuntu, Debian) or `.rpm` (Fedora, openSUSE) and may ask for your password; on other distributions it installs the AppImage without `sudo`.

Want to see what the command does first? Read [install.ps1](scripts/install.ps1) or [install.sh](scripts/install.sh).

### Updating

Nebulon tells you when there's a new version: the status bar shows **Update to x.y.z**. Click it, read what's new, and click **Update now**. Nebulon closes, installs the new version and opens again with your sessions as they were. You can also check any time by clicking the version number in the status bar, or in *Settings → About*.

Running the install command again does the same thing.

### Download the installer instead

Prefer a normal download? Get the file for your computer from **[Releases](../../releases/latest)**:

| Your computer | File |
|---|---|
| Windows 10 / 11 | `Nebulon_x.y.z_x64-setup.exe` (or the `.msi`) |
| Mac with Apple chip (M1 and later) | `Nebulon_x.y.z_aarch64.dmg` |
| Mac with Intel chip | `Nebulon_x.y.z_x64.dmg` |
| Linux | `.deb`, `.rpm` or `.AppImage` |

Nebulon isn't signed with a paid Apple or Microsoft certificate yet, so the first launch of a **downloaded** installer shows a warning. It's safe to continue; the checksums for every file are in `SHA256SUMS.txt` on the release page.

- **macOS** ("Nebulon can't be opened" or "is damaged"): open the `.dmg`, drag Nebulon to Applications, then open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to the Nebulon message. Or run this once in Terminal:
  ```sh
  xattr -dr com.apple.quarantine /Applications/Nebulon.app
  ```
- **Windows** ("Windows protected your PC"): click **More info**, then **Run anyway**.
- **Linux AppImage:** make it executable (`chmod +x Nebulon_*.AppImage`). If it doesn't start, install FUSE 2 (`sudo apt install libfuse2`).

Copies installed from a downloaded `.msi`, `.deb` or `.rpm` can't update themselves; Nebulon shows a link to the download page instead.

<details>
<summary>Uninstall</summary>

- **Windows:** *Settings → Apps → Nebulon → Uninstall*.
- **macOS:** drag `Nebulon.app` from Applications to the Bin, and delete `~/.local/bin/nebulon`.
- **Linux:** `sudo apt remove nebulon` or `sudo dnf remove nebulon`; for the AppImage, delete `~/.local/bin/nebulon`.

Your sessions, notes and settings stay in the data folder (shown in *Settings → About*) until you delete it.

</details>

<details>
<summary>Troubleshooting</summary>

- **"Claude Code not found":** check that `claude` runs in a terminal. If it does, but Nebulon still can't find it, set its full path in *Settings → General → Claude command* (run `where claude` on Windows or `which claude` on macOS/Linux to find it).
- **The `nebulon` command isn't found right after installing:** open a new terminal window. On macOS/Linux, make sure `~/.local/bin` is on your `PATH`.
- **"Check for updates" fails:** check your internet connection, or update with the install command above.
- **Something else:** *Settings → About → Diagnostics log* has the log file to attach to an [issue](../../issues).

</details>

Nebulon itself only connects to the internet to check GitHub for updates; your sessions, notes and files stay on your computer. (Claude Code talks to Anthropic as usual.)

### Build from source

```bash
# prerequisites: Rust (stable), Node 20+, CMake and libclang (for whisper.cpp),
# and on Linux: libwebkit2gtk-4.1-dev librsvg2-dev libasound2-dev
git clone https://github.com/ktsrivastava29/nebulon && cd nebulon
npm install
npm run app:dev      # run with hot reload
npm run app:build    # produce installers in src-tauri/target/release/bundle/
```

## Quickstart

1. **+ Session** → name it `builder`, pick your project folder, role `builder`.
2. **+ Session** again → `tester`, same folder, role `tester`. It runs on Haiku by default.
3. Drag both onto a new cluster, then click the cluster to see them side by side.
4. Tell the tester: *"When I say go, run the test suite and report failures to the builder with `nebulon send builder`."*
5. Quit Nebulon or reboot your machine. On the next launch everything is back where it was, and both conversations have resumed.

Or open **Templates** (▦) and pick **Builder + Tester**, which sets up the same thing in one step.

### Keyboard

| Shortcut (Cmd on macOS) | Action |
|---|---|
| `Ctrl+Shift+N` | New session |
| `Ctrl+Shift+↑ / ↓` | Previous / next session |
| `Ctrl+Shift+F` | Forward the focused session's output |
| `Ctrl+Shift+B` | Toggle sidebar |
| `Ctrl+Shift+E` | File changes panel |
| `Ctrl+Shift+O` | Notes |
| `Ctrl+Shift+Y` | Side question (btw) |
| `Ctrl+Alt+C` | Copy Claude's last response |
| `Ctrl+F` | Find in session |
| `Ctrl+Shift+T` | New terminal |
| `Ctrl+Shift+D` | Speak (speech to text) |
| `Shift+Enter` | New line in Claude's prompt or a terminal (Enter sends) |
| `Ctrl+click` a file path | Open it in your editor at that line |
| `Ctrl+Alt+K` (`⌘K` on macOS) | Clear the screen |
| `Ctrl+Shift+H` | Import Claude Code conversations |
| `Ctrl+Shift+K` | Templates |
| `Ctrl+Shift+C / V` | Copy / paste in the terminal |
| Double-click a name | Rename it inline |

All app shortcuts use `Ctrl+Shift` so that `Ctrl+B`, `Ctrl+R` and other keys reach your shell and Claude unchanged.

## The `nebulon` CLI (session-to-session coordination)

Inside any Nebulon session, `nebulon` is already on `PATH` and connected to the app. Claude can run it with its Bash tool. When *Peer awareness* is on (the default), Claude is told the CLI exists.

```text
nebulon list [--json]                       sessions, clusters, status, model
nebulon read <session> [--lines 80]         a peer's recent screen, as clean text
nebulon send <session> "message"            type into a peer and press Enter (stdin with -)
nebulon keys <session> esc | enter | down…  press keys (answer a prompt, interrupt)
nebulon wait <session> --until idle         block until the peer finishes (or waiting/exited)
nebulon spawn --name t2 --role tester --prompt "run e2e tests"   start a helper session
nebulon status|start|stop|restart <session>
```

Example of a builder/tester loop, all run by Claude:

```bash
nebulon send tester "Run the test suite against my last change and report back"
nebulon wait tester --until idle --timeout 900
nebulon read tester --lines 60
```

Sessions are matched by name, case-insensitively, or by id. If two sessions share a name, the one in the caller's own cluster wins. A session can never spawn a peer with more privileges than it has.

## Architecture

```
┌────────────────────────────── Nebulon (one ~8 MB binary) ──────────────────────────────┐
│  WebView UI (vanilla TS + xterm.js)        │  Rust core (Tauri v2)                       │
│  sidebar · cluster grid · dialogs          │                                             │
│        ▲  raw-byte Channel per terminal    │  Core ── SessionRt × N ── portable-pty      │
│        │  events: status / workspace       │   │        │  reader thread → scrollback log│
│        ▼  invoke(): create/start/forward…  │   │        └─ waiter thread → exit/resume   │
│                                            │   ├─ Store: workspace.json (atomic + .bak)  │
│                                            │   ├─ conflict: git roots / worktrees        │
│                                            │   ├─ changes · skills · notes · history     │
│                                            │   └─ control server 127.0.0.1:<rand>+token  │
└────────────────────────────────────────────┴───────────────▲─────────────────────────────┘
                                                             │ one JSON line per request
                        `nebulon send/read/wait/spawn` ──────┤  (same binary, CLI mode)
                        Claude Code hooks → `nebulon hook` ──┘  (exact status, session id)
```

Main decisions. The full rationale is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

- **Tauri v2 instead of Electron.** It uses the OS webview, so the installer is about 2 MB (measured: Windows NSIS 1.97 MB; the binary is 7.8 MB) instead of 100 MB or more, and idle RAM is a fraction of Electron's. Tauri also has native bundlers for dmg, msi/nsis, deb, rpm and AppImage.
- **The backend owns the sessions; the UI is only a view.** PTYs live in Rust. Output streams to the UI over a raw-byte channel, and the UI can reload without losing anything.
- **Persistence that tolerates crashes.** `workspace.json` is written atomically (tmp → fsync → rename) and keeps a `.bak`. Scrollback is an append-only log per session, so a power cut loses at most about 300 ms of output and can't corrupt earlier history.
- **Exact status from hooks.** Nebulon passes `--settings` with hooks to each Claude session. Your own Claude settings are never modified.
- **One binary is both the GUI and the CLI.** No sidecar to install, and the CLI always matches the app version.

## Persistence & safety guarantees

| Event | What survives |
|---|---|
| Clean quit | Everything. Running sessions restart on the next launch per *Settings → Safety → After restart*. |
| Crash / kill -9 / power loss | Workspace as of the last change (debounced to 300 ms). Scrollback up to the last ~300 ms. A damaged main file falls back to `.bak`, and the corrupt copy is kept as `*.corrupt-<ts>` for inspection. |
| Claude conversation missing | The tab still opens with its history. A fresh conversation starts and the reason is printed in the terminal. |
| Resume fails at runtime | If `claude --resume` exits with an error within 8 s, Nebulon automatically starts a fresh conversation once. |
| Folder deleted | The session starts in your home folder and prints a note. |
| Second Nebulon launch | Focuses the existing window instead of running two instances on the same workspace. |

Data lives in your per-user data dir: `%APPDATA%\nebulon`, `~/Library/Application Support/nebulon` or `~/.local/share/nebulon`. Set `NEBULON_DATA_DIR` to override it, for example for a portable install.

## Platform notes

- **Windows.** Uses ConPTY. Nebulon answers ConPTY's start-up cursor query itself, so sessions run even before the UI attaches. npm `.cmd` shims are launched through PowerShell with literal quoting, so paths with spaces work.
- **macOS / Linux.** The `PATH` comes from your login shell, with a 4 s timeout. Skip-permissions mode is refused when Nebulon runs as root, matching Claude Code's own rule.
- **Resizing.** Each pane reports its exact size to its PTY, debounced. The cluster grid uses columns, rows or a grid, chosen per cluster.

## Configuration reference

Everything is set from the UI (*Settings ⚙*) and stored in `workspace.json`:

| Setting | Default |
|---|---|
| Claude command | `claude` |
| Token saver | on. Routes: architect `opus/high`, builder `opus`, reviewer `sonnet`, tester `haiku/low`, scout `haiku/low` |
| Precedence | model/effort: session › role (if token saver on) › cluster › default › Claude's default |
| Permission flags | Normal `--permission-mode manual`, Auto `--permission-mode auto`, Skip `--dangerously-skip-permissions` (editable in case Claude Code renames them) |
| Allow skip-permissions | off |
| After restart | restart running sessions, keep skip-permission ones paused |
| Status hooks / peer awareness / pass `--name` / conflict warnings | on |
| Scrollback on disk | 4 MB per session (compacted to the newest half when full) |

## Contributing

PRs are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Run `npm test` to execute the Rust unit tests and the headless integration tests, which use real PTYs, the control socket and simulated crash/restore.

## License

[MIT](LICENSE). Not affiliated with Anthropic. "Claude" and "Claude Code" are trademarks of Anthropic.
