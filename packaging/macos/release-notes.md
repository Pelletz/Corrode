A native desktop client for Codex, for macOS 11 or newer on Apple Silicon and Intel.

## Install

1. You need the Codex CLI: `brew install codex` or `npm install -g @openai/codex`.
2. Open the `.dmg` and drag **Corrode** onto **Applications**.
3. Corrode is not signed with an Apple Developer ID, so macOS blocks the first start.
   Open it once, then go to **System Settings → Privacy & Security** and click **Open Anyway**.
   Or run this once in Terminal:
   ```bash
   xattr -dr com.apple.quarantine /Applications/Corrode.app
   ```

You can sign in with ChatGPT from inside Corrode.

Corrode is an independent project and is not affiliated with, endorsed by or sponsored by OpenAI.
