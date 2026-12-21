<p align="center"><img src="assets/ghost.gif" width="192" alt="Corrode's pixel ghost, floating and blinking"></p>

<h1 align="center">Corrode</h1>

<p align="center">
  <b>A small, native desktop client for Codex, written in Rust.</b><br>
  One window, one process, no browser engine. The official Codex app-server does the agent work, Corrode draws it.
</p>

<p align="center">
  <a href="#-why-corrode">🎯 Why</a> •
  <a href="#-principles">🧭 Principles</a> •
  <a href="#️-how-it-works">⚙️ How it works</a> •
  <a href="#️-milestones">🛤️ Milestones</a> •
  <a href="#-build-it-yourself">🔧 Build</a> •
  <a href="#-under-the-hood">🧩 Under the hood</a> •
  <a href="#-questions">🙋 Questions</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/stage-early%20days-red" alt="Stage: early days">
  <img src="https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust" alt="Made with Rust">
  <img src="https://img.shields.io/badge/GUI-egui-e67e22" alt="GUI: egui">
  <img src="https://img.shields.io/badge/protocol-JSON--RPC%202.0-6f42c1" alt="Protocol: JSON-RPC 2.0">
  <img src="https://img.shields.io/badge/runs%20on-Windows%20%7C%20Linux%20%7C%20macOS-0078d6" alt="Runs on Windows, Linux and macOS">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
</p>

> [!IMPORTANT]
> **Early days.** There's no release yet. This page describes where Corrode is headed, and the [Milestones](#️-milestones) show how far it has come.

> [!NOTE]
> Corrode is independently developed and is not affiliated with, endorsed by or sponsored by OpenAI. Codex and ChatGPT are trademarks of OpenAI.

---

## 🎯 Why Corrode

<img align="right" src="assets/ghost.gif" width="192" alt="Corrode's pixel ghost, floating and blinking">

OpenAI publishes the **Codex app-server**, an open-source JSON-RPC interface made for putting your own interface on top of Codex. Corrode is such an interface: a small native window that talks to a real, documented protocol instead of a reverse-engineered one.

Corrode is not meant to replace the official Codex app. If you want every feature, use that. Corrode aims to be **small, fast to start and easy to read**.

---

## 🧭 Principles

| | Principle | What it means in practice |
|---|---|---|
| 🪶 | **Thin client** | Codex does the agent work. Corrode never handles your tokens, chat history or files itself; it only talks to the official `codex app-server`. |
| ⚡ | **Native and light** | One Rust process with an egui window. No Electron, no WebView, no Node.js. |
| ✅ | **Approvals you can read** | When Codex wants to run a command or change a file, you see exactly what and why, and decide with one key. |
| 📖 | **Code you can read** | The codebase is meant to be understood. Small crates, clear names, comments where the protocol is tricky. |
| ⌨️ | **Keyboard first** | Send, stop, approve and switch threads without the mouse. |
| 👻 | **A face for the agent** | A small pixel ghost shows what Codex is doing right now. Always the same ghost, at the same pixel resolution. |

---

## ⚙️ How it works

```
 ┌────────────────────────┐   JSON-RPC 2.0 over stdio   ┌─────────────────────────┐
 │        Corrode         │ ──────────────────────────▶ │    codex app-server     │
 │  egui window           │   requests: thread/start,   │  (official, open source)│
 │  threads · composer ·  │   turn/start, …             │                         │
 │  approvals · diffs     │ ◀────────────────────────── │  agent loop · sandbox · │
 │                        │   notifications + approval  │  auth · history         │
 └────────────────────────┘   requests                  └────────────┬────────────┘
                                                                     │
                                                                     ▼
                                                           OpenAI (your ChatGPT
                                                           plan or API key)
```

<img align="right" src="assets/ghost-at-work.gif" width="192" alt="The ghost thinks, gets an idea, takes out a laptop, types, runs a command, packs the laptop away and hops with joy">

1. Corrode starts `codex app-server` as a child process. By default it speaks newline-delimited JSON over stdin and stdout.
2. It introduces itself with `initialize` (including its `clientInfo`) and then sends `initialized`.
3. A conversation is a **thread**. Each message you send starts a **turn** (`thread/start`, `turn/start`).
4. Codex streams back what happens as notifications, for example `item/agentMessage/delta` for text as it's written, `item/commandExecution/outputDelta` for command output and `turn/diff/updated` for file changes.
5. When Codex needs permission, the app-server asks Corrode, for example with `item/commandExecution/requestApproval` or `item/fileChange/requestApproval`. Corrode shows the request and sends back your answer.

Sign-in, models and limits come from the same interface (`account/read`, `account/login/start`, `model/list`, `account/rateLimits/read`).

---

## 🛤️ Milestones

<img align="right" src="assets/ghost-done.gif" width="192" alt="The ghost hops with joy">

✅ done • 🚧 in progress • ⏳ next • 💭 idea

### 🔌 Milestone 1: "Hello, app-server"

| Task | |
|---|---|
| Cargo workspace, CI with `fmt`, `clippy` and tests | ✅ |
| Start `codex app-server`, read and write JSON-RPC messages | ✅ |
| Handshake: `initialize` and `initialized` | ✅ |
| Show the signed-in account and available models | ✅ |
| Rust types checked against the official JSON schema | ✅ |

### 💬 Milestone 2: "First conversation"

| Task | |
|---|---|
| Pick a project folder and start a thread | ✅ |
| Send a message, stream the answer live | ✅ |
| Stop a running turn | ✅ |
| Show commands Codex runs and their output | ✅ |

### ✅ Milestone 3: "Approvals and changes"

| Task | |
|---|---|
| Approval dialog for commands and file changes | ⏳ |
| Diff view for changed files | ⏳ |
| Token usage and rate limits in the status bar | ⏳ |

### 📚 Milestone 4: "Daily driver"

| Task | |
|---|---|
| Thread list: resume, delete, rename, archive | 🚧 |
| Sign in from inside Corrode | ⏳ |
| Several threads open as tabs | ⏳ |
| First release builds for Windows, Linux and macOS | ⏳ |

### 💭 Ideas for later

- A compact always-on-top mode that only shows running threads and pending approvals
- Connecting to an app-server on another machine
- Themes

### 🚫 Out of scope

Building a separate agent, calling OpenAI's API directly, or storing credentials. All of that stays with the official Codex app-server.

---

## 🔧 Build it yourself

<img align="right" src="assets/ghost-typing.gif" width="192" alt="The ghost typing on a laptop">

No download yet, but you can follow along from source.

**You'll need:**

- [Rust](https://rustup.rs/) via rustup
- [Git](https://git-scm.com/)
- The **Codex CLI**, installed and signed in (`codex login`), with a ChatGPT plan that includes Codex or an OpenAI API key
- On Windows: the [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) ("Desktop development with C++")
- On Linux: a few system libraries for the GUI, listed in [eframe's README](https://github.com/emilk/egui/tree/main/crates/eframe)

**Then:**

```bash
git clone https://github.com/<your-name>/corrode.git
cd corrode
cargo run --release
```

Corrode looks for `codex` on your `PATH`. To use another binary, set the `CORRODE_CODEX` environment variable to its path.

---

## 🧩 Under the hood

**Workspace:**

| Part | Job | Crates it uses |
|---|---|---|
| `apps/corrode` | Window, screens, keyboard control | `eframe`, `egui`, `rfd`, `pulldown-cmark` |
| `crates/rpc` | Starting the app-server, JSON-RPC over stdio | `tokio`, `serde_json` |
| `crates/protocol` | Message types, checked against `codex app-server generate-json-schema` | `serde` |
| `crates/session` | Threads, turns, items and pending approvals as app state | – |
| `crates/ghost` | The pixel ghost: one 8 × 8 sprite, its scenes and the animator that links them | – |

**Why hand-written types?** The app-server protocol is large and keeps growing. Corrode only models the fields it shows. Tests check the types against the official schema (`codex app-server generate-json-schema --out ./schemas`), so a renamed or removed field shows up when the schema is updated, not as a crash. Generated types would reject any new value a newer Codex adds.

Names and crates may still change.

---

## 🙋 Questions

<img align="right" src="assets/ghost-thinking.gif" width="192" alt="The ghost thinking">

<details>
<summary><b>Is this allowed?</b></summary>

Yes. The app-server is OpenAI's documented, open-source interface for building your own Codex experience. Corrode doesn't modify Codex, doesn't scrape anything and doesn't touch your credentials. It's just another window onto the same app-server the official tools use.
</details>

<details>
<summary><b>Does it use my ChatGPT plan?</b></summary>

Corrode uses whatever your Codex CLI is signed in with: your ChatGPT plan or an API key. Usage counts exactly as it would in the official Codex tools.
</details>

<details>
<summary><b>Is my code sent anywhere new?</b></summary>

No. Corrode runs the app-server on your PC and talks to it locally. What reaches OpenAI is decided by Codex, the same as in the terminal.
</details>

<details>
<summary><b>Why not just use the official app?</b></summary>

If it works for you, do. Corrode is meant as a lighter alternative.
</details>

<details>
<summary><b>Why "Corrode"?</b></summary>

Things written in Rust corrode, in a good way. 🦀
</details>

---

## 👋 Join in

Ideas, questions and code reviews are all welcome.

- 💡 **Ideas and questions:** open an [issue](https://github.com/<your-name>/corrode/issues).
- 🐛 **Bugs:** describe what you did and what happened.
- 🛠️ **Code:** comment on an issue that you're on it, then send a pull request.

Before a pull request, please run:

```bash
cargo fmt --all && cargo clippy --workspace && cargo test --workspace
```

---

## ⚖️ License

MIT, see [LICENSE](LICENSE).

Codex, ChatGPT and OpenAI are trademarks of OpenAI. They're named here only to describe what Corrode works with.

<p align="center">🦀 Built in Rust · ⭐ Star it to follow along</p>
