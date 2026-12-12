# Security policy

Nebulon launches processes, can run Claude Code with permission prompts disabled, and exposes a local control socket, so we take security reports seriously.

## Reporting a vulnerability

**Please do not open a public issue.** Report privately via
[GitHub → Security → Report a vulnerability](https://github.com/ktsrivastava29/nebulon/security/advisories/new).

Include affected version, OS, reproduction steps and impact. We aim to acknowledge within 72 hours and to ship a fix or mitigation for confirmed issues as quickly as possible.

## Supported versions

Only the latest release receives security fixes during 0.x.

## Security model (summary)

- The control server binds to `127.0.0.1` on a random port (at most 32 connections, 1 MiB per request) and every request needs a token.
  - **Your token** (random per launch) is written to `control.json` in the data folder, which is private to your user (0700 on Linux/macOS) and deleted when Nebulon quits. The `nebulon` CLI in your own terminal uses it.
  - **Each session gets its own token** in its environment. Nebulon identifies the caller from the token alone; nothing in a request can claim to be another session.
- A session can never gain permissions through Nebulon. It cannot start a peer with more permissions than its own (judged by the peer's final mode, including cluster, role and default settings; a shell counts as unrestricted). It cannot type into, start, stop or restart a more powerful session. It cannot answer another session's permission prompt unless it is unrestricted itself, and it can only report its own hook status.
- Skip-permissions mode is locked by default, enforced in the backend when the process starts, and refused for root.
- Arguments for `claude` cannot be turned into flags: values are passed as `--flag=value`, the initial prompt follows `--`, and model and effort names are validated. When `claude` is an npm `.cmd` shim on Windows, arguments are PowerShell-quoted, including typographic quotes.
- Links in terminals open in the system browser only for `http`/`https` URLs. The window loads no remote content (strict CSP), and the webview has no shell or filesystem plugins.
- Anything that runs as your OS user can read your files, including `control.json`. Nebulon does not defend against other programs of the same user. A session in skip-permissions or auto mode can run commands as you, by design.
- Terminal history (`scrollback/*.log`) is stored unencrypted in the data folder. Don't run sessions that print secrets you can't have on disk, or clear their history afterwards.
- Nebulon never modifies your Claude Code settings; hooks are injected per session via `--settings`.
