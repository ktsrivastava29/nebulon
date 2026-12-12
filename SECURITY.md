# Security policy

Nebulon launches processes, can run Claude Code with permission prompts disabled, and exposes a local control socket, so we take security reports seriously.

## Reporting a vulnerability

**Please do not open a public issue.** Report privately via
[GitHub → Security → Report a vulnerability](https://github.com/ktsrivastava29/nebulon/security/advisories/new).

Include affected version, OS, reproduction steps and impact. We aim to acknowledge within 72 hours and to ship a fix or mitigation for confirmed issues as quickly as possible.

## Supported versions

Only the latest release receives security fixes during 0.x.

## Security model (summary)

- The control server binds to `127.0.0.1` on a random port and requires a random per-launch token. The token is passed only to Nebulon's own child processes (environment) and written to `control.json` in the user's private data folder. Anything that runs as your OS user can read that file; Nebulon does not defend against other processes of the same user.
- Skip-permissions mode is locked by default, enforced in the backend, refused for root, and cannot be escalated through `nebulon spawn`.
- Terminal history (`scrollback/*.log`) is stored unencrypted in the data folder. Don't run sessions that print secrets you can't have on disk, or clear their history afterwards.
- Nebulon never modifies your Claude Code settings; hooks are injected per session via `--settings`.
