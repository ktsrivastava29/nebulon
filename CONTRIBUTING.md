# Contributing to Nebulon

Thanks for helping. Nebulon aims to stay **small, dependable and cross-platform**. Every change should keep those three properties.

## Dev setup

| Need | Version |
|---|---|
| Rust | stable (1.77+) |
| Node | 20+ |
| Linux only | `libwebkit2gtk-4.1-dev librsvg2-dev libappindicator3-dev patchelf` |
| macOS | Xcode command-line tools |
| Windows | WebView2 (built into Windows 11), MSVC build tools |

```bash
npm install
npm run app:dev        # Vite dev server + Tauri window with hot reload
npm test               # Rust unit + headless integration tests (real PTYs)
npm run typecheck      # TypeScript
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Point a dev build at a scratch workspace so your real one isn't touched:

```bash
NEBULON_DATA_DIR=/tmp/nebulon-dev npm run app:dev
```

## Project layout

```
src/                  frontend (vanilla TS + xterm.js)
  api.ts              typed IPC bridge (mirrors Rust model)
  state.ts            snapshot store + events
  terminals.ts        xterm instances (one per session, re-parented between views)
  sidebar.ts views.ts dialogs.ts ui.ts
src-tauri/src/
  core.rs             session runtime (GUI-agnostic, testable)
  model.rs store.rs scrollback.rs claude.rs conflict.rs control.rs cli.rs platform.rs
  commands.rs lib.rs  Tauri glue
src-tauri/tests/      headless integration tests
docs/ARCHITECTURE.md  design rationale — read before structural changes
```

## Ground rules

- **The core stays GUI-agnostic.** `core.rs` must not import `tauri`. Expose new behavior as a `Core` method, wrap it in `commands.rs`, and test it in `tests/integration.rs`.
- **Persistence changes must be backward compatible.** New fields need `#[serde(default)]`. Never rename a serialized field without keeping an alias.
- **Safety checks belong in the backend.** UI checks are convenience only. Anything about skip-permissions must also be enforced in `Core`.
- **No new runtime dependency without a reason.** State the size and benefit in the PR.
- **Cross-platform by default.** If you touch PTY, paths, shells or process handling, say in the PR which OSes you tested. CI runs all three.
- **Don't modify the user's own Claude config.** Use per-session flags (`--settings`, `--append-system-prompt`) instead.

## Pull requests

1. Fork, then branch from `main`.
2. Keep PRs focused. Include tests for behavior changes.
3. `npm test`, `npm run typecheck` and clippy must pass.
4. For UI changes, add a screenshot or GIF.
5. Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:` …).

## Releasing (maintainers)

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. `git tag v0.x.y && git push --tags`
3. The **Release** workflow builds dmg (arm64 + x64), msi + nsis, deb, rpm and AppImage into a draft release. Review it, then publish.
4. Optional signing: set the `APPLE_*` secrets for macOS notarization.

## Reporting bugs

Include your OS, Nebulon version (Settings footer), `claude --version`, and steps to reproduce. For persistence bugs, attach `workspace.json` from the data dir, after removing any private paths.
