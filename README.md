<p align="center"><img src="assets/ghost.gif" width="192" alt="Corrode's pixel ghost"></p>

<h1 align="center">Corrode</h1>

<p align="center">
  <b>A native desktop client for Codex, written in Rust.</b><br>
  Built on the official Codex app-server. No Electron, no WebView.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/status-pre--release-57606a?style=flat-square&labelColor=24292f" alt="Status: pre-release">
  <img src="https://img.shields.io/badge/Rust-2024-57606a?style=flat-square&logo=rust&labelColor=24292f" alt="Rust 2024">
  <img src="https://img.shields.io/badge/platform-macOS-57606a?style=flat-square&labelColor=24292f" alt="Platform: macOS">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-57606a?style=flat-square&labelColor=24292f" alt="License: MIT"></a>
</p>

<p align="center"><img src="assets/demo.gif" width="900" alt="Corrode in use: a question is sent, the ghost thinks and types, the answer streams in"></p>

> [!NOTE]
> Corrode is an independent project and is not affiliated with, endorsed by or sponsored by OpenAI. Codex is a trademark of OpenAI.

## Features

<img align="right" src="assets/ghost-done.gif" width="176" alt="The ghost hops with joy">

Corrode is a thin client. It starts `codex app-server` as a child process and talks to it over JSON-RPC. Sign-in, history and all agent work stay with Codex; Corrode never calls the OpenAI API and never stores credentials.

- Start a conversation in any project folder and choose the model
- Answers stream in live, rendered as Markdown with tables and code blocks
- Commands Codex runs are shown with their output, file changes as diffs
- Approve commands and file changes in the chat (⌘⏎ to allow)
- Three access levels per chat: read-only, workspace, and full access behind a confirmation
- Context fill and plan limits next to the model, with details on click
- Stop a running turn at any time
- Resume, rename, archive and delete conversations from the sidebar
- Sign in with ChatGPT from inside the app; Codex keeps the sign-in
- An animated pixel ghost shows what the agent is currently doing

> [!IMPORTANT]
> Corrode is in early development. Expect rough edges, and review what you approve.

## Performance

<p align="center"><img src="assets/performance.svg" width="760" alt="Cold start: Corrode 0.95 s, Codex app 1.99 s. Memory when idle: Corrode 204 MB, Codex app 1,360 MB"></p>

Measured with the 0.5.0 test build next to the official Codex app on the same Mac. Memory counts every process of each app, including its own `codex app-server`.

## Architecture

```
┌───────────────┐   requests (JSON-RPC, stdio)   ┌──────────────────┐
│    Corrode    │ ─────────────────────────────▶ │ codex app-server │ ──▶ OpenAI
│  egui window  │ ◀───────────────────────────── │    (official)    │
└───────────────┘   notifications, approvals     └──────────────────┘
```

<img align="right" src="assets/ghost-at-work.gif" width="176" alt="The ghost at work">

| Crate | Responsibility |
|---|---|
| `apps/corrode` | Window, views and widgets (`eframe`, `egui`) |
| `crates/rpc` | Child process and JSON-RPC client (`tokio`) |
| `crates/protocol` | Message types, tested against the app-server's JSON schema |
| `crates/session` | Application state: threads, turns, items |
| `crates/ghost` | Ghost sprite, scenes and animator, no dependencies |

The protocol types are written by hand and only cover what Corrode uses. Tests compare them against the schema from `codex app-server generate-json-schema`, so protocol changes surface in CI instead of at runtime.

## Roadmap

| Phase | Scope | Status |
|---|---|---|
| **0.1** Protocol | App-server process, handshake, account and model list, schema-checked types, CI | ✅ |
| **0.2** Conversations | Threads, streaming answers, command output, interrupting turns | ✅ |
| **0.3** Approvals | Approval cards for commands and file changes, diff view, access levels, context and rate-limit usage | ✅ |
| **0.4** Threads | Resume, delete, rename and archive threads; sign-in inside the app | ✅ |
| **0.5** macOS release | Downloadable `.app` and `.dmg` on GitHub Releases | ✅ |
| **0.6** Everything Codex shows | Reasoning summaries, plans and to-dos, web searches, MCP tool calls, images, sub-agents, compaction, warnings, the whole turn's diff | ⏳ |
| **0.7** Better input | Images, `@` file mentions, skills, steering a running turn, queued messages, reasoning effort and speed | ⏳ |
| **0.8** Every question Codex asks | Questions to the user, permission requests, MCP elicitations | ⏳ |
| **0.9** Thread tools | Fork, undo, compact, code review, goals, search, sections | ⏳ |
| **0.10** Workspace | Built-in terminal, file browser, Git status | ⏳ |
| **0.11** Settings | Defaults for model, effort and access; MCP servers, skills, plugins and apps; usage | ⏳ |
| Later | Linux and Windows builds, voice | 💭 |

## Download

Get the `.dmg` from the [latest release](https://github.com/Pelletz/Corrode/releases/latest). It runs on macOS 11 or newer, on Apple Silicon and Intel.

1. Install the Codex CLI: `brew install codex` or `npm install -g @openai/codex`.
2. Open the `.dmg` and drag Corrode onto Applications.
3. Corrode is not signed with an Apple Developer ID, so macOS blocks the first start. Open it once, then click **Open Anyway** in **System Settings → Privacy & Security**.

## Building from source

<img align="right" src="assets/ghost-typing.gif" width="176" alt="The ghost typing on a laptop">

**Requirements**

- [Rust](https://rustup.rs/) (stable)
- The [Codex CLI](https://github.com/openai/codex). You can sign in from inside Corrode

**Build and run**

```bash
git clone https://github.com/Pelletz/Corrode.git
cd Corrode
cargo run --release -p corrode
```

Corrode finds `codex` through your shell's `PATH`, also when it is opened from Finder. To use a different binary, set `CORRODE_CODEX` to its path.

To build the app bundle and the `.dmg` yourself, run `scripts/package-macos.sh` on a Mac. Pushing a tag like `v0.5.0` does the same on GitHub Actions and publishes a release.

Corrode targets macOS first. Linux and Windows builds come later.

## Contributing

Issues and pull requests are welcome. Before opening a pull request, please run:

```bash
cargo fmt --all && cargo clippy --workspace -- -D warnings && cargo test --workspace
```

## License

[MIT](LICENSE)
