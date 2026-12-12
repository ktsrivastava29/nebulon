## What & why

<!-- What does this change and which problem does it solve? Link issues: Fixes #123 -->

## How I tested

- [ ] `npm test` (Rust unit + headless integration)
- [ ] `npm run typecheck`
- [ ] `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
- [ ] Ran the app (`npm run app:dev`) on: <!-- Windows / macOS / Linux -->

## Screenshots

<!-- For UI changes: before / after -->

## Checklist

- [ ] New persisted fields use `#[serde(default)]` (old workspaces still load)
- [ ] Safety-relevant checks are enforced in the backend, not only the UI
- [ ] Docs updated (README / docs/) if behavior changed
